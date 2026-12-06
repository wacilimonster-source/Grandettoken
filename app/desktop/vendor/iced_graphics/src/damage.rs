//! Compute the damage between frames.
use crate::core::Rectangle;

#[cfg(windows)]
thread_local! {
    static REPAINT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Repaint the next frame on this Windows event-loop thread after exposing a hidden window.
#[cfg(windows)]
pub fn repaint_next_frame() {
    REPAINT.set(true);
}

/// Diffs the damage regions given some previous and current primitives.
pub fn diff<T>(
    previous: &[T],
    current: &[T],
    bounds: impl Fn(&T) -> Vec<Rectangle>,
    diff: impl Fn(&T, &T) -> Vec<Rectangle>,
) -> Vec<Rectangle> {
    // The compositor returns before `group` when the damage list is empty.
    #[cfg(windows)]
    if REPAINT.get() {
        return vec![Rectangle::INFINITE];
    }

    let damage = previous.iter().zip(current).flat_map(|(a, b)| diff(a, b));

    if previous.len() == current.len() {
        damage.collect()
    } else {
        let (smaller, bigger) = if previous.len() < current.len() {
            (previous, current)
        } else {
            (current, previous)
        };

        // Extend damage by the added/removed primitives
        damage
            .chain(bigger[smaller.len()..].iter().flat_map(bounds))
            .collect()
    }
}

/// Computes the damage regions given some previous and current primitives.
pub fn list<T>(
    previous: &[T],
    current: &[T],
    bounds: impl Fn(&T) -> Vec<Rectangle>,
    are_equal: impl Fn(&T, &T) -> bool,
) -> Vec<Rectangle> {
    diff(previous, current, &bounds, |a, b| {
        if are_equal(a, b) {
            vec![]
        } else {
            bounds(a).into_iter().chain(bounds(b)).collect()
        }
    })
}

/// Groups the given damage regions that are close together inside the given
/// bounds.
pub fn group(mut damage: Vec<Rectangle>, bounds: Rectangle) -> Vec<Rectangle> {
    // A fresh surface skips `diff` and already repaints. Consume the marker here in both cases.
    #[cfg(windows)]
    if REPAINT.replace(false) {
        return vec![bounds];
    }

    const AREA_THRESHOLD: f32 = 20_000.0;

    // A NaN distance compared equal to every other distance with partial_cmp's
    // fallback, breaking transitivity. Keep the distance key but use a total order.
    damage.sort_by(|a, b| {
        a.center()
            .distance(crate::core::Point::ORIGIN)
            .total_cmp(&b.center().distance(crate::core::Point::ORIGIN))
    });

    let mut output = Vec::new();
    let mut scaled = damage
        .into_iter()
        .filter_map(|region| region.intersection(&bounds))
        .filter(|region| region.width >= 1.0 && region.height >= 1.0);

    if let Some(mut current) = scaled.next() {
        for region in scaled {
            let union = current.union(&region);

            if union.area() - current.area() - region.area() <= AREA_THRESHOLD {
                current = union;
            } else {
                output.push(current);
                current = region;
            }
        }

        output.push(current);
    }

    output
}
