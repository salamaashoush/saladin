//! Video memory: what the game holds, what the card has left, and what gives
//! way when that is too little.

use std::time::Duration;

use bevy::prelude::*;
use bevy::render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy};
use bevy::render::renderer::{RenderAdapter, RenderDevice};
use bevy::time::Real;
use serde_json::{Value, json};

use super::overrides::RenderOverrides;
use saladin_bridge::{GraphicsQuality, Notice, Screen, Settings};

use super::quality::ActiveQuality;

pub const MB: u64 = 1 << 20;

/// Video memory a tier may use, at 1440p with a grown town and an army on
/// screen. High has to leave an 8 GB card room for a desktop.
pub fn budget(tier: GraphicsQuality) -> u64 {
    MB * match tier {
        GraphicsQuality::Low => 1200,
        GraphicsQuality::Medium => 1600,
        GraphicsQuality::High => 2000,
        GraphicsQuality::Ultra => 2400,
    }
}

/// Bytes the card keeps free beyond a tier's budget, for the next town, the
/// next army and whatever else runs on the machine.
const RESERVE: u64 = 192 * MB;

/// What the driver says about the memory on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub card: u64,
    /// The whole process, with the driver's own buffers and compiled pipelines.
    pub ours: u64,
    /// The most this process may hold before the card is full. Other programs
    /// shrink it.
    pub allowance: u64,
}

impl Room {
    pub fn left(&self) -> u64 {
        self.allowance.saturating_sub(self.ours)
    }
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoMemory {
    /// Bytes in textures and buffers the renderer asked for.
    pub held: Option<u64>,
    /// The same with the unused ends of the blocks they lie in.
    pub reserved: Option<u64>,
    pub room: Option<Room>,
}

impl VideoMemory {
    pub fn line(&self) -> Option<String> {
        let held = self.held? / MB;
        Some(match self.room {
            Some(room) => format!("video {held} MB held, {} MB in all, {} MB left", room.ours / MB, room.left() / MB),
            None => format!("video {held} MB held"),
        })
    }
}

/// The best tier memory allows, if that is less than the player asked for. It
/// only ever falls during a match: a picture that changes back and forth is
/// worse than a plain one.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryCap(pub Option<GraphicsQuality>);

impl MemoryCap {
    pub fn hold(self, wanted: GraphicsQuality) -> GraphicsQuality {
        self.0.map_or(wanted, |cap| wanted.min(cap))
    }

    fn below(tier: GraphicsQuality) -> Option<Self> {
        GraphicsQuality::ALL.into_iter().rev().find(|lower| *lower < tier).map(|lower| Self(Some(lower)))
    }
}

/// The best tier up to `wanted` whose budget the card can still hold.
fn fitting(wanted: GraphicsQuality, room: Room) -> GraphicsQuality {
    GraphicsQuality::ALL
        .into_iter()
        .rev()
        .find(|tier| *tier <= wanted && budget(*tier) + RESERVE <= room.allowance)
        .unwrap_or(GraphicsQuality::Low)
}

/// Rendering that has begun to fail for want of memory.
#[derive(Resource, Default)]
struct Shortage {
    since: Option<Duration>,
}

/// How long a cheaper tier gets to bring the picture back.
const GRACE: Duration = Duration::from_secs(2);

/// Set when the renderer cannot go on. `main` then puts the match away and
/// closes the game.
#[derive(Resource)]
pub struct OutOfVideoMemory;

/// Blocks the allocator carves textures and buffers out of. Its own choice of
/// 256 MB left a third of what the game took from the card unused.
pub fn block_sizes() -> wgpu_types::MemoryHints {
    wgpu_types::MemoryHints::Manual { suballocated_device_memory_block_size: 32 * MB..64 * MB }
}

pub struct VideoMemoryPlugin;

impl Plugin for VideoMemoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VideoMemory>()
            .init_resource::<MemoryCap>()
            .init_resource::<Shortage>()
            .insert_resource(RenderErrorHandler(on_error))
            .add_systems(PreUpdate, (measure, limit).chain().before(super::quality::select_quality));
    }
}

fn measure(
    time: Res<Time<Real>>,
    device: Option<Res<RenderDevice>>,
    adapter: Option<Res<RenderAdapter>>,
    overrides: Res<RenderOverrides>,
    mut next: Local<Duration>,
    mut memory: ResMut<VideoMemory>,
) {
    if time.elapsed() < *next {
        return;
    }
    *next = time.elapsed() + Duration::from_secs(1);
    let report = device.and_then(|device| device.wgpu_device().generate_allocator_report());
    let mut room = adapter.and_then(|adapter| ask_driver(&adapter));
    if let (Some(room), Some(pretended)) = (&mut room, overrides.video_memory) {
        room.card = room.card.min(pretended);
        room.allowance = room.allowance.min(pretended);
    }
    memory.set_if_neq(VideoMemory {
        held: report.as_ref().map(|report| report.total_allocated_bytes),
        reserved: report.as_ref().map(|report| report.total_reserved_bytes),
        room,
    });
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn ask_driver(adapter: &RenderAdapter) -> Option<Room> {
    use ash::vk;
    // SAFETY: the handles are only read from, and the guard keeps the adapter
    // and its instance alive until they have been used.
    let adapter = unsafe { adapter.as_hal::<wgpu::hal::api::Vulkan>() }?;
    let instance = adapter.shared_instance();
    if instance.instance_api_version() < vk::API_VERSION_1_1
        || !adapter.physical_device_capabilities().supports_extension(ash::ext::memory_budget::NAME)
    {
        return None;
    }
    let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
    let mut properties = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
    // SAFETY: the version and the extension that define both structures were
    // checked above.
    unsafe { instance.raw_instance().get_physical_device_memory_properties2(adapter.raw_physical_device(), &mut properties) };
    let heaps = properties.memory_properties;
    // Cards that show the processor a window of their memory list it as a
    // small heap of its own; the pictures live in the largest one.
    let index = (0..heaps.memory_heap_count as usize)
        .filter(|i| heaps.memory_heaps[*i].flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
        .max_by_key(|i| heaps.memory_heaps[*i].size)?;
    Some(Room { card: heaps.memory_heaps[index].size, ours: budget.heap_usage[index], allowance: budget.heap_budget[index] })
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn ask_driver(_: &RenderAdapter) -> Option<Room> {
    None
}

/// Lowers the cap before the card is full. A new wish of the player's and a new
/// match are tried afresh.
fn limit(
    memory: Res<VideoMemory>,
    config: Res<Settings>,
    active: Res<ActiveQuality>,
    state: Option<Res<State<Screen>>>,
    mut wish: Local<Option<Option<GraphicsQuality>>>,
    mut cap: ResMut<MemoryCap>,
    mut notices: Option<ResMut<Messages<Notice>>>,
) {
    let between_matches = state.is_some_and(|state| state.is_changed() && matches!(state.get(), Screen::Menu | Screen::Loading));
    let fresh = wish.replace(config.graphics) != Some(config.graphics) || between_matches;
    if fresh {
        cap.set_if_neq(MemoryCap(None));
    }
    let Some(room) = memory.room.filter(|_| memory.is_changed() || active.is_changed() || fresh) else { return };
    let lowered = if cap.0.is_none() {
        let wanted = active.wanted;
        Some(MemoryCap(Some(fitting(wanted, room)))).filter(|cap| cap.hold(wanted) < wanted)
    } else if memory.is_changed() && room.left() < RESERVE / 2 {
        MemoryCap::below(active.tier)
    } else {
        None
    };
    if let Some(lowered) = lowered {
        lower(&mut cap, lowered, notices.as_deref_mut());
    }
}

fn lower(cap: &mut MemoryCap, to: MemoryCap, notices: Option<&mut Messages<Notice>>) {
    let Some(tier) = to.0 else { return };
    warn!("video memory is short: graphics drop to {}", tier.label());
    *cap = to;
    if let Some(notices) = notices {
        notices.write(Notice::Said(format!("Video memory is short. Graphics lowered to {}.", tier.label())));
    }
}

/// What a failed frame means: `None` when it has nothing to do with memory.
fn verdict(kind: ErrorType, since: Option<Duration>, now: Duration) -> Option<Verdict> {
    match (kind, since) {
        // What was refused stays invalid and is complained about every frame
        // until the cheaper tier replaces it.
        (ErrorType::OutOfMemory | ErrorType::Validation, Some(since)) if now.saturating_sub(since) > GRACE => Some(Verdict::GiveUp),
        (ErrorType::Validation, Some(_)) => Some(Verdict::Wait),
        (ErrorType::OutOfMemory, _) => Some(Verdict::Lower),
        // A driver that runs dry while drawing takes the device with it.
        (ErrorType::DeviceLost, Some(_)) => Some(Verdict::GiveUp),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Lower,
    Wait,
    GiveUp,
}

fn on_error(error: &RenderError, main: &mut World, _: &mut World) -> RenderErrorPolicy {
    if main.contains_resource::<OutOfVideoMemory>() {
        return RenderErrorPolicy::StopRendering;
    }
    let now = main.resource::<Time<Real>>().elapsed();
    let mut shortage = main.resource_mut::<Shortage>();
    let since = shortage.since;
    let Some(verdict) = verdict(error.ty, since, now) else {
        error!("the renderer failed: {:?} {}", error.ty, error.description);
        crate::inspector::trail::crash(&format!("the renderer failed: {:?} {}", error.ty, error.description));
        main.write_message(AppExit::error());
        return RenderErrorPolicy::StopRendering;
    };
    shortage.since = since.or(Some(now));
    let lower_tier = MemoryCap::below(main.resource::<ActiveQuality>().tier);
    match (verdict, lower_tier) {
        (Verdict::Wait, _) => RenderErrorPolicy::Ignore,
        (Verdict::Lower, Some(to)) => {
            main.resource_scope(|main, mut cap: Mut<MemoryCap>| {
                lower(&mut cap, to, main.get_resource_mut::<Messages<Notice>>().as_deref_mut());
            });
            RenderErrorPolicy::Ignore
        }
        _ => {
            error!("video memory ran out");
            main.insert_resource(OutOfVideoMemory);
            RenderErrorPolicy::StopRendering
        }
    }
}

/// `{"query": "memory"}`: what the game holds, largest allocations first.
pub fn report(world: &World) -> Value {
    let memory = world.resource::<VideoMemory>();
    let mut named: std::collections::BTreeMap<String, (u64, u32)> = default();
    if let Some(report) = world.get_resource::<RenderDevice>().and_then(|device| device.wgpu_device().generate_allocator_report()) {
        for allocation in report.allocations {
            let sum = named.entry(allocation.name).or_default();
            sum.0 += allocation.size;
            sum.1 += 1;
        }
    }
    let mut named: Vec<_> = named.into_iter().collect();
    named.sort_by_key(|(_, (bytes, _))| std::cmp::Reverse(*bytes));
    let mb = |bytes: u64| (bytes as f64 / MB as f64 * 10.0).round() / 10.0;
    json!({
        "tier": world.resource::<ActiveQuality>().tier.label(),
        "budget_mb": mb(budget(world.resource::<ActiveQuality>().tier)),
        "held_mb": memory.held.map(mb),
        "reserved_mb": memory.reserved.map(mb),
        "process_mb": memory.room.map(|room| mb(room.ours)),
        "allowance_mb": memory.room.map(|room| mb(room.allowance)),
        "card_mb": memory.room.map(|room| mb(room.card)),
        "largest": named.iter().take(40).map(|(name, (bytes, count))| json!([name, mb(*bytes), count])).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(allowance: u64, ours: u64) -> Room {
        Room { card: 8192 * MB, ours: ours * MB, allowance: allowance * MB }
    }

    #[test]
    fn a_full_card_gets_the_best_tier_that_still_fits() {
        use GraphicsQuality::*;
        assert_eq!(fitting(Ultra, room(24_000, 0)), Ultra);
        assert_eq!(fitting(High, room(24_000, 0)), High, "nobody gets more than they asked for");
        assert_eq!(fitting(High, room(7_000, 0)), High, "an 8 GB card with a desktop on it carries High");
        assert_eq!(fitting(Ultra, room(100, 0)), Low);
        let just_short = (budget(High) + RESERVE) / MB - 1;
        assert_eq!(fitting(High, room(just_short, 0)), Medium);
    }

    fn app(memory: Room) -> App {
        let mut app = App::new();
        app.init_resource::<Settings>()
            .init_resource::<RenderOverrides>()
            .init_resource::<Time<Real>>()
            .init_resource::<Messages<Notice>>()
            .init_resource::<MemoryCap>()
            .init_resource::<Shortage>()
            .insert_resource(VideoMemory { room: Some(memory), ..default() })
            .add_plugins(super::super::quality::QualityPlugin)
            .add_systems(PreUpdate, limit.before(super::super::quality::select_quality));
        app
    }

    fn tier(app: &App) -> GraphicsQuality {
        app.world().resource::<ActiveQuality>().tier
    }

    #[test]
    fn a_shrinking_card_lowers_the_picture_once_and_says_so() {
        let mut app = app(room(8000, 1000));
        app.update();
        assert_eq!(tier(&app), GraphicsQuality::High);
        app.world_mut().resource_mut::<VideoMemory>().room = Some(room(1050, 1000));
        app.update();
        let lowered = tier(&app);
        assert!(lowered < GraphicsQuality::High);
        assert_eq!(app.world().resource::<Messages<Notice>>().len(), 1);
        app.world_mut().resource_mut::<VideoMemory>().room = Some(room(8000, 900));
        app.update();
        app.update();
        assert_eq!(tier(&app), lowered, "it does not flicker back up");
        app.world_mut().resource_mut::<Settings>().graphics = Some(GraphicsQuality::High);
        app.update();
        app.update();
        assert_eq!(tier(&app), GraphicsQuality::High, "the player may ask again");
        app.world_mut().resource_mut::<VideoMemory>().room = Some(room(1050, 1000));
        app.update();
        app.world_mut().resource_mut::<VideoMemory>().room = Some(room(8000, 900));
        app.insert_resource(State::new(Screen::Loading));
        app.update();
        app.update();
        assert_eq!(tier(&app), GraphicsQuality::High, "and every match starts from their wish");
    }

    #[test]
    fn a_refused_allocation_lowers_the_tier_before_it_ends_the_game() {
        let failure = |ty| RenderError { ty, description: String::new(), source: None };
        let mut app = app(room(8000, 1000));
        app.update();
        let mut render = World::new();
        let answer = on_error(&failure(ErrorType::OutOfMemory), app.world_mut(), &mut render);
        assert!(matches!(answer, RenderErrorPolicy::Ignore));
        app.update();
        assert_eq!(tier(&app), GraphicsQuality::Medium);
        let answer = on_error(&failure(ErrorType::Validation), app.world_mut(), &mut render);
        assert!(matches!(answer, RenderErrorPolicy::Ignore));
        assert!(!app.world().contains_resource::<OutOfVideoMemory>());
        app.world_mut().resource_mut::<Time<Real>>().advance_by(GRACE * 2);
        let answer = on_error(&failure(ErrorType::Validation), app.world_mut(), &mut render);
        assert!(matches!(answer, RenderErrorPolicy::StopRendering));
        assert!(app.world().contains_resource::<OutOfVideoMemory>());
    }

    #[test]
    fn a_fault_that_is_not_about_memory_is_never_excused() {
        let now = Duration::from_secs(9);
        for kind in [ErrorType::Validation, ErrorType::Internal, ErrorType::DeviceLost] {
            assert_eq!(verdict(kind, None, now), None);
        }
        assert_eq!(verdict(ErrorType::Internal, Some(now), now), None);
        assert_eq!(verdict(ErrorType::DeviceLost, Some(now), now), Some(Verdict::GiveUp));
    }
}
