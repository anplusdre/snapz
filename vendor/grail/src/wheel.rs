//! Touchpad scrolling that never stalls (fed by `Ctx::input_scroll`, one `Wheel` per axis). Windows delivers a two-finger swipe as a ramp of small
//! line events while the fingers are down, then ~300 ms of nothing, then the whole inertia as ONE
//! event of 5-80 lines. Grail applies each as it comes: scroll, stop, jump. Here the motion is
//! one continuous speed: finger events are paid out almost at once and set the speed; when the
//! fingers stop the view keeps that speed (slowly fading) through the driver's pause; when the
//! inertia event lands, its distance (minus what already coasted) is paid out as a glide that
//! STARTS at the current speed and slows down, so a full-length swipe runs top to bottom without
//! a break. Paid by frame time, so it is even at any frame rate. Units: lines, + is up.

const LIVE_TAU: f32 = 0.02; // seconds for the live queue to drain by ~63%
const COAST_TAU: f32 = 0.7; // speed fade while coasting through the driver's pause (slow: no stall)
const COAST_MAX: f64 = 0.6; // give up coasting if no flush came within this many seconds
const FINGER_GAP: f64 = 0.03; // no finger event for this long: the fingers have stopped
const FLUSH: f32 = 4.0; // lines that can make an event an inertia flush, not a finger...
const FLUSH_GAP: f64 = 0.1; // ...but only after this long with no input (a fast swipe sums to many lines per frame)

#[derive(Default)]
pub struct Wheel {
    live: f32,    // finger deltas not yet applied
    vel: f32,     // current speed, lines/s
    coasted: f32, // moved while waiting for the flush; taken off it when it lands
    rest: f32,    // glide distance left
    k: f32,       // glide slow-down rate, 1/s
    gliding: bool,
    last_small: f64,
    last_input: f64,
    last: f64,
    direct: f32, // the last step's finger input as it came: no smoothing, no coast, no inertia flush
}

impl Wheel {
    pub fn busy(&self) -> bool {
        self.live != 0.0 || self.gliding || self.vel.abs() > 0.5
    }

    /// The last `step`'s finger input as it came, for views that follow the fingers exactly (a
    /// canvas that pans and zooms): no smoothing, no coasting after the fingers stop, and Windows'
    /// inertia flush left out.
    pub fn direct(&self) -> f32 {
        self.direct
    }

    /// Drops what is still to be paid out (the queue, the coast, the glide), so nothing moves after
    /// a view that follows the fingers took the input. The timing is kept, so a flush that lands
    /// later is still told from a finger.
    pub fn stop(&mut self) {
        (self.live, self.vel, self.coasted, self.rest, self.gliding) = (0.0, 0.0, 0.0, 0.0, false);
    }

    /// One frame at time `now` with `raw` lines of input: the lines to scroll this frame.
    pub fn step(&mut self, now: f64, raw: f32) -> f32 {
        let dt = ((now - self.last) as f32).clamp(0.001, 0.05);
        self.last = now;
        self.direct = 0.0;
        if raw != 0.0 {
            let quiet = now - self.last_input > FLUSH_GAP;
            self.last_input = now;
            if !(raw.abs() >= FLUSH && quiet) {
                self.direct = raw;
            }
            if raw.abs() >= FLUSH && quiet {
                // the inertia: what is left of it after the part already coasted (never reversing it)
                let rest = if raw * self.coasted > 0.0 {
                    if raw.abs() > self.coasted.abs() {
                        raw - self.coasted
                    } else {
                        0.0
                    }
                } else {
                    raw
                };
                self.coasted = 0.0;
                if rest == 0.0 && self.vel.abs() > 0.5 {
                    // coasting already covered it: slow down from the current speed, never stop dead
                    self.rest = self.vel / 6.0;
                    self.k = 6.0;
                    self.gliding = true;
                } else if rest != 0.0 {
                    // start at the speed we are already moving (so there is no stop), or a gentle
                    // one when we were still; slow down so the distance is covered
                    let v0 = if self.vel * rest > 0.0 {
                        self.vel.abs()
                    } else {
                        0.0
                    }
                    .max(rest.abs() * 2.0);
                    self.vel = v0 * rest.signum();
                    // slowing down from v0 needs at least v0/6 of distance (never stop dead)
                    self.rest = rest.signum() * rest.abs().max(v0 / 6.0);
                    self.k = (v0 / self.rest.abs()).clamp(1.0, 6.0);
                    self.gliding = true;
                } else {
                    self.vel = 0.0;
                }
            } else {
                self.live += raw;
                self.last_small = now;
                self.coasted = 0.0; // a new gesture
                self.gliding = false;
                self.rest = 0.0;
            }
        }
        // the last crumb is paid whole (taking it zeroes the queue: subtracting it again would flip
        // its sign every frame, and the view would shake by a pixel forever)
        let live_out = if self.live.abs() < 0.01 {
            self.live
        } else {
            self.live * (1.0 - (-dt / LIVE_TAU).exp())
        };
        self.live -= live_out;
        let mut out = live_out;
        if self.gliding {
            let step = self.vel * dt;
            if (self.rest - step) * self.rest <= 0.0 || self.vel.abs() < 0.3 {
                out += self.rest; // the end: pay what is left
                (self.rest, self.vel, self.gliding) = (0.0, 0.0, false);
            } else {
                out += step;
                self.rest -= step;
                self.vel *= (-self.k * dt).exp();
            }
        } else if raw != 0.0 {
            // fingers: the speed is what they are doing now
            let a = 1.0 - (-dt / 0.03).exp();
            self.vel = self.vel * (1.0 - a) + raw / dt * a;
        } else if self.vel.abs() > 0.5 && now - self.last_small < COAST_MAX {
            // no input this frame: keep the speed (the live queue's tail alone would dip), fading
            // only once the fingers are really off
            let need = self.vel * dt;
            let extra = if (need - live_out) * self.vel > 0.0 {
                need - live_out
            } else {
                0.0
            };
            out += extra;
            self.coasted += extra;
            if now - self.last_small >= FINGER_GAP {
                self.vel *= (-dt / COAST_TAU).exp();
            }
        } else {
            self.vel = 0.0;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(w: &mut Wheel, frames: usize, mut input: impl FnMut(usize) -> f32) -> Vec<f32> {
        let mut t = 1.0;
        (0..frames)
            .map(|f| {
                t += 0.008;
                w.step(t, input(f))
            })
            .collect()
    }

    /// A Windows swipe: finger events (1 line per frame) for 15 frames, a ~300 ms pause, then one
    /// 30-line inertia event. The view must keep moving the whole time, never lurch.
    #[test]
    fn swipe_never_stalls() {
        let mut w = Wheel::default();
        let outs = run(&mut w, 400, |f| {
            if f < 15 {
                1.0
            } else if f == 53 {
                30.0
            } else {
                0.0
            }
        });
        // through the pause and the landing of the inertia event the speed is continuous: no
        // frame stops or jumps by more than a quarter of the one before it (after the start-up)
        assert!(outs[..70].iter().all(|o| *o > 0.2), "stalled {outs:?}");
        assert!(
            outs[3..70]
                .windows(2)
                .all(|w| (w[1] - w[0]).abs() <= 0.25 * w[0]),
            "stop/jump {outs:?}"
        );
        assert!(outs.iter().all(|o| *o < 2.0), "lurch {outs:?}");
        let total: f32 = outs.iter().sum();
        assert!(total >= 15.0, "total {total}");
        // speed through the pause stays near the finger speed, it does not fall off a cliff
        assert!(
            outs[30] > 0.5 * outs[10],
            "faded: {} vs {}",
            outs[30],
            outs[10]
        );
    }

    /// 6 lines per frame (several events per frame) is still finger input, paid at once.
    #[test]
    fn fast_swipe_is_not_a_flush() {
        let mut w = Wheel::default();
        let outs = run(&mut w, 20, |f| if f == 0 { 0.5 } else { 6.0 });
        assert!(
            outs[2..].iter().all(|o| *o > 3.0),
            "treated as a flush {outs:?}"
        );
    }

    /// A small swipe comes to rest: nothing is paid out once it ends (a crumb flipping sign each
    /// frame shook the view by a pixel while the pointer stayed over it).
    #[test]
    fn small_swipe_comes_to_rest() {
        let mut w = Wheel::default();
        let outs = run(&mut w, 400, |f| if f == 0 { -0.37 } else { 0.0 });
        assert!(
            outs[300..].iter().all(|o| *o == 0.0),
            "never rests {:?}",
            &outs[300..310]
        );
        assert!(!w.busy() && w.live == 0.0, "live {}", w.live);
    }
}
