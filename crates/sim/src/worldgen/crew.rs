use std::sync::Mutex;

/// Threads that share out pure per-item work. Results land by position, so the
/// answer never depends on how many hands there were.
#[derive(Clone, Copy)]
pub struct Crew(usize);

const ROWS_PER_TURN: usize = 14;

impl Crew {
    pub fn new(hands: usize) -> Crew {
        Crew(hands.max(1))
    }

    pub fn every_core() -> Crew {
        Crew::new(std::thread::available_parallelism().map_or(1, |n| n.get().min(8)))
    }

    pub fn hands(self) -> usize {
        self.0
    }

    /// This crew divided into `parts` smaller ones.
    pub fn split(self, parts: usize) -> Crew {
        Crew::new(self.0 / parts)
    }

    pub fn share<J: Send>(self, jobs: impl Iterator<Item = J> + Send, work: impl Fn(J) + Sync) {
        if self.0 == 1 {
            jobs.for_each(work);
            return;
        }
        let queue = Mutex::new(jobs);
        let hand = || {
            loop {
                let job = queue.lock().expect("no worker panics while holding the queue").next();
                match job {
                    Some(job) => work(job),
                    None => break,
                }
            }
        };
        std::thread::scope(|s| {
            for _ in 1..self.0 {
                s.spawn(hand);
            }
            hand();
        });
    }

    /// Fill rows of `width` in place.
    pub fn rows<T: Send>(self, out: &mut [T], width: usize, f: impl Fn(usize, &mut [T]) + Sync) {
        self.share(out.chunks_mut(width * ROWS_PER_TURN).enumerate(), |(turn, block)| {
            for (k, row) in block.chunks_mut(width).enumerate() {
                f(turn * ROWS_PER_TURN + k, row);
            }
        });
    }

    /// A square grid from a function of its cell.
    pub fn grid<T: Send + Clone + Default>(self, side: usize, f: impl Fn(usize, usize) -> T + Sync) -> Vec<T> {
        let mut out = vec![T::default(); side * side];
        self.rows(&mut out, side, |y, row| {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = f(x, y);
            }
        });
        out
    }

    /// `f` over every item, in order.
    pub fn map<A: Sync, B: Send>(self, items: &[A], f: impl Fn(&A) -> B + Sync) -> Vec<B> {
        let mut out: Vec<Option<B>> = items.iter().map(|_| None).collect();
        self.share(out.iter_mut().zip(items), |(slot, item)| *slot = Some(f(item)));
        out.into_iter().map(|b| b.expect("every slot was handed out")).collect()
    }
}
