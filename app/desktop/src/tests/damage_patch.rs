//! 回归：`vendor/iced_graphics` 对 `damage::group` 的本地补丁。
//!
//! 上游按「到原点的距离」用 `partial_cmp(..).unwrap_or(Equal)` 给重绘区域排序，非有限坐标的区域与谁比都「相等」，
//! 破坏全序，标准库排序直接 panic（release 配置下 panic=abort，整个程序退出）。
//! 这里保留一份上游原函数，只为证明坏样本确实会让上游 panic、好样本的结果与上游逐个相同。
use std::cmp::Ordering;

use iced::advanced::graphics::damage;
use iced::{Point, Rectangle, Size};

const BOUNDS: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 1400.0,
    height: 900.0,
};
const NAN_REGION: Rectangle = Rectangle {
    x: f32::NAN,
    y: f32::NAN,
    width: f32::NAN,
    height: f32::NAN,
};

/// 上游 iced_graphics 0.13.0 的 `damage::group`，原样照抄。
fn upstream_group(mut damage: Vec<Rectangle>, bounds: Rectangle) -> Vec<Rectangle> {
    const AREA_THRESHOLD: f32 = 20_000.0;

    damage.sort_by(|a, b| {
        a.center()
            .distance(Point::ORIGIN)
            .partial_cmp(&b.center().distance(Point::ORIGIN))
            .unwrap_or(Ordering::Equal)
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

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn region(rng: &mut Rng) -> Rectangle {
    Rectangle::new(
        Point::new(
            (rng.next() % 1400) as f32,
            (rng.next() % 900) as f32,
        ),
        Size::new(
            1.0 + (rng.next() % 400) as f32,
            1.0 + (rng.next() % 300) as f32,
        ),
    )
}

/// `bad` 个全 NaN 区域（曾由一张没能加载的 Logo 产生）随机夹在普通区域之间。
fn sample(seed: u64, count: usize, bad: usize) -> Vec<Rectangle> {
    let mut rng = Rng(seed);
    let mut regions: Vec<Rectangle> = (0..count).map(|_| region(&mut rng)).collect();
    for _ in 0..bad {
        let at = (rng.next() % (regions.len() as u64 + 1)) as usize;
        regions.insert(at, NAN_REGION);
    }
    regions
}

fn is_finite(region: &Rectangle) -> bool {
    region.x.is_finite()
        && region.y.is_finite()
        && region.width.is_finite()
        && region.height.is_finite()
}

#[test]
fn patched_group_matches_upstream_on_finite_regions() {
    for count in [0usize, 1, 8, 40, 200] {
        for seed in 0..30u64 {
            let regions = sample(seed, count, 0);
            assert_eq!(
                damage::group(regions.clone(), BOUNDS),
                upstream_group(regions, BOUNDS),
                "{count} 个区域"
            );
        }
    }
}

#[test]
fn patched_group_survives_the_regions_that_crash_the_upstream_sort() {
    let mut upstream_panicked = 0usize;
    let mut cases = 0usize;

    for count in [16usize, 20, 32, 100] {
        for bad in 1..5usize {
            for seed in 0..20u64 {
                let regions = sample(seed * 131 + bad as u64, count, bad);
                cases += 1;

                let panicked =
                    std::panic::catch_unwind(|| upstream_group(regions.clone(), BOUNDS)).is_err();
                upstream_panicked += usize::from(panicked);

                for region in damage::group(regions, BOUNDS) {
                    assert!(
                        is_finite(&region) && region.width >= 1.0 && region.height >= 1.0,
                        "补丁后仍有非法区域 {region:?}"
                    );
                }
            }
        }
    }

    // 样本必须真会让上游排序 panic，否则这条回归证明不了补丁。
    assert!(
        upstream_panicked * 4 > cases,
        "{cases} 组样本里上游只 panic 了 {upstream_panicked} 次"
    );
}
