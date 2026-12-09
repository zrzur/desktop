//! Where the main window opens, and how big (was `src/native/windowPlace.ts`).
//! Plain numbers in and out, so it is tested without a window.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saved {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub maximised: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub min_width: f64,
    pub min_height: f64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub maximised: bool,
}

/// The first size, like other desktop chat apps
pub const DEFAULT_SIZE: (f64, f64) = (1280.0, 720.0);
/// The narrowest the app's three columns fit in
pub const MIN_SIZE: (f64, f64) = (940.0, 500.0);
/// How much of a screen a new window may take at most
const MAX_SHARE: f64 = 0.9;
/// Pixels of a window that must be on a screen for it to count as there
const VISIBLE: f64 = 120.0;
/// A "normal" size this close to a whole screen is none: it was taken while
/// the window was being maximised. Restored to it, the window would look
/// maximised still (the restore button would seem to do nothing).
const FULL_SHARE: f64 = 0.92;

/// The window as big as (nearly) the whole screen
pub fn fills(width: f64, height: f64, area: &Area) -> bool {
    width >= area.width * FULL_SHARE && height >= area.height * FULL_SHARE
}

/// The first size on a screen, in its middle
fn middle(area: &Area, min_width: f64, min_height: f64) -> (f64, f64, f64, f64) {
    let width = clamp(DEFAULT_SIZE.0, min_width, (area.width * MAX_SHARE).floor());
    let height = clamp(
        DEFAULT_SIZE.1,
        min_height,
        (area.height * MAX_SHARE).floor(),
    );
    (
        (area.x + (area.width - width) / 2.0).round(),
        (area.y + (area.height - height) / 2.0).round(),
        width,
        height,
    )
}

fn clamp(n: f64, low: f64, high: f64) -> f64 {
    n.max(low).min(high)
}

/// The width and height two rectangles share
fn overlap(a: &Area, b: &Area) -> Option<(f64, f64)> {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    (w > 0.0 && h > 0.0).then_some((w, h))
}

pub fn place(saved: Option<Saved>, areas: &[Area], primary: &Area) -> Place {
    // a screen smaller than the minimum gets a smaller minimum
    let min_width = MIN_SIZE.0.min((primary.width * MAX_SHARE).floor());
    let min_height = MIN_SIZE.1.min((primary.height * MAX_SHARE).floor());
    let valid = saved.filter(|s| {
        [s.x, s.y, s.width, s.height].iter().all(|v| v.is_finite())
            && s.width > 0.0
            && s.height > 0.0
    });
    if let Some(s) = valid {
        // the screen it shares most with, and only if enough of its top
        // shows (the title bar must stay reachable)
        let top = Area {
            x: s.x,
            y: s.y,
            width: s.width,
            height: s.height.min(48.0),
        };
        let shown = |area: &Area| match overlap(&top, area) {
            Some((w, h)) if w >= VISIBLE.min(s.width) => w * h,
            _ => 0.0,
        };
        let home = areas
            .iter()
            .filter(|a| shown(a) > 0.0)
            .max_by(|a, b| shown(a).total_cmp(&shown(b)));
        if let Some(home) = home {
            if fills(s.width, s.height, home) {
                // maximised (or not) as it was, but its normal size is the
                // first one again, in the middle of that screen
                let (x, y, width, height) = middle(home, min_width, min_height);
                return Place {
                    min_width,
                    min_height,
                    x,
                    y,
                    width,
                    height,
                    maximised: s.maximised,
                };
            }
            let width = clamp(s.width, min_width, home.width);
            let height = clamp(s.height, min_height, home.height);
            return Place {
                min_width,
                min_height,
                width,
                height,
                x: clamp(s.x, home.x - width + VISIBLE, home.x + home.width - VISIBLE),
                y: clamp(s.y, home.y, home.y + home.height - 48.0),
                maximised: s.maximised,
            };
        }
    }
    // first start, or the screen it was on is gone: the middle of the main one
    let (x, y, width, height) = middle(primary, min_width, min_height);
    Place {
        min_width,
        min_height,
        width,
        height,
        x,
        y,
        maximised: valid.map(|s| s.maximised).unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Area = Area {
        x: 0.0,
        y: 25.0,
        width: 1920.0,
        height: 1055.0,
    };
    const LEFT: Area = Area {
        x: -1920.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };

    fn saved(x: f64, y: f64, width: f64, height: f64, maximised: bool) -> Option<Saved> {
        Some(Saved {
            x,
            y,
            width,
            height,
            maximised,
        })
    }

    #[test]
    fn first_start_is_1280_by_720_in_the_middle() {
        let p = place(None, &[MAIN], &MAIN);
        assert_eq!((p.width, p.height), (1280.0, 720.0));
        assert_eq!(p.x, 320.0);
        assert_eq!(p.y, 25.0 + ((1055.0f64 - 720.0) / 2.0).round());
        assert_eq!((p.min_width, p.min_height), MIN_SIZE);
    }

    #[test]
    fn a_small_screen_shrinks_the_window_and_its_minimum() {
        let small = Area {
            x: 0.0,
            y: 0.0,
            width: 1024.0,
            height: 600.0,
        };
        let p = place(None, &[small], &small);
        assert!(p.width <= 1024.0 * 0.9 && p.height <= 600.0 * 0.9);
        assert!(p.min_width <= p.width && p.min_height <= p.height);
    }

    #[test]
    fn the_old_place_comes_back_also_left_of_the_main_screen() {
        let p = place(
            saved(-1500.0, 100.0, 1200.0, 800.0, true),
            &[MAIN, LEFT],
            &MAIN,
        );
        assert_eq!(
            (p.x, p.y, p.width, p.height, p.maximised),
            (-1500.0, 100.0, 1200.0, 800.0, true)
        );
    }

    #[test]
    fn a_screen_that_is_gone_means_the_middle_again() {
        let p = place(saved(5000.0, 3000.0, 1200.0, 800.0, false), &[MAIN], &MAIN);
        assert_eq!((p.width, p.height), (1280.0, 720.0));
        assert_eq!(p.x, 320.0);
    }

    #[test]
    fn too_small_or_off_the_top_is_put_right() {
        let p = place(saved(100.0, -500.0, 300.0, 300.0, false), &[MAIN], &MAIN);
        assert_eq!((p.width, p.height), (1280.0, 720.0));
        let q = place(saved(100.0, 100.0, 300.0, 300.0, false), &[MAIN], &MAIN);
        assert_eq!((q.width, q.height), (940.0, 500.0));
    }

    #[test]
    fn a_whole_screen_normal_size_comes_back_as_the_first_size() {
        // what a maximise used to leave behind (1920×1032 work area)
        let work = Area {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1032.0,
        };
        let p = place(saved(-8.0, -8.0, 1920.0, 1032.0, true), &[work], &work);
        assert_eq!((p.width, p.height), (1280.0, 720.0));
        assert_eq!((p.x, p.y), (320.0, 156.0));
        assert!(p.maximised);
        // on the left screen: the middle of that one
        let q = place(
            saved(-1920.0, 0.0, 1910.0, 1070.0, false),
            &[MAIN, LEFT],
            &MAIN,
        );
        assert_eq!((q.x, q.width, q.maximised), (-1600.0, 1280.0, false));
        // a big window that is not the whole screen stays as it was
        let r = place(saved(10.0, 40.0, 1600.0, 900.0, false), &[MAIN], &MAIN);
        assert_eq!((r.width, r.height), (1600.0, 900.0));
    }
}
