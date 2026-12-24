use super::*;
use saladin_sim::rules::TRIBUTE_PCT;
use saladin_sim::{Goods, SiteKind};

/// Unrest after a grant changes hands or kind.
const UNREST: u64 = 60 * TICKS_PER_SECOND;
const TERMS_AFTER: u64 = 60 * TICKS_PER_SECOND;
const TERMS_OPEN: u64 = 30 * TICKS_PER_SECOND;
const TERMS_REST: u64 = 90 * TICKS_PER_SECOND;

pub(super) fn carry_out(world: &mut World, player: u64, command: PlayerCommand) -> Result<(), Why> {
    use PlayerCommand as C;
    let tick = world.resource::<Tick>().0;
    match command {
        C::SetGrant { site, grant } => {
            let e = own(world, player, site)?;
            let mut s = world.get_mut::<Site>(e).ok_or(Why::WrongKind)?;
            if s.kind != SiteKind::Village {
                return Err(Why::WrongKind);
            }
            if s.grant == grant {
                return Err(Why::Nothing);
            }
            (s.grant, s.settled_at) = (grant, tick + UNREST);
            Ok(())
        }
        C::Choose { choice } => {
            let mut c = get_mut::<Council>(world, player).ok_or(Why::Gone)?;
            let moment = c.open.take().ok_or(Why::NotNow)?;
            c.made.push((moment, choice));
            Ok(())
        }
        C::Answer { call } => {
            let mut c = get_mut::<Cause>(world, player).ok_or(Why::Gone)?;
            let offer = c.offer.ok_or(Why::NotNow)?;
            if !offer.calls.contains(&call) {
                return Err(Why::Nothing);
            }
            (c.offer, c.answered) = (None, Some(call));
            Ok(())
        }
        C::OfferTerms { place } => {
            let mut s = get_mut::<Siege>(world, place).ok_or(Why::NotNow)?;
            if s.by != player {
                return Err(Why::NotYours);
            }
            let resting = matches!(s.terms, Terms::Refused { until } if tick < until);
            if tick < s.since + TERMS_AFTER || resting {
                return Err(Why::NotNow);
            }
            if matches!(s.terms, Terms::Offered { .. } | Terms::Accepted) {
                return Err(Why::Nothing);
            }
            s.terms = Terms::Offered { until: tick + TERMS_OPEN };
            world.resource_mut::<Chronicle>().0.push(Event::TermsOffered { place, by: player });
            Ok(())
        }
        C::AnswerTerms { place, accept } => {
            let e = own(world, player, place)?;
            let mut s = world.get_mut::<Siege>(e).ok_or(Why::NotNow)?;
            if !matches!(s.terms, Terms::Offered { .. }) {
                return Err(Why::NotNow);
            }
            s.terms = if accept { Terms::Accepted } else { Terms::Refused { until: tick + TERMS_REST } };
            world.resource_mut::<Chronicle>().0.push(Event::TermsAnswered { place, accepted: accept });
            Ok(())
        }
        C::Capitulate => {
            get_mut::<Realm>(world, player).ok_or(Why::Gone)?.fallen_at = Some(tick);
            world.resource_mut::<Chronicle>().0.push(Event::RealmFell { player });
            Ok(())
        }
        C::Tribute { to, good, amount } => {
            let ally = get::<Realm>(world, to).ok_or(Why::Gone)?;
            if to == player || ally.fallen_at.is_some() || ally.team != team_of(world, player) {
                return Err(Why::WrongKind);
            }
            if amount <= 0 {
                return Err(Why::Nothing);
            }
            pay(world, player, &Goods::of(&[(good, amount)]))?;
            let amount = (i64::from(amount) * i64::from(TRIBUTE_PCT) / 100) as i32;
            refund(world, to, &Goods::of(&[(good, amount)]));
            world.resource_mut::<Chronicle>().0.push(Event::Gift { from: player, to, good, amount });
            Ok(())
        }
        C::Signal { at, kind } => {
            world.resource_mut::<Chronicle>().0.push(Event::Signal { from: player, at, kind });
            Ok(())
        }
        _ => Err(Why::WrongKind),
    }
}
