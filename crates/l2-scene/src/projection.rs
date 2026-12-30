//! Keep the previous image visible until all rows for its replacement are ready.
use super::*;
use bevy::platform::time::Instant;
use std::time::Duration;
type Pose = (Vec3, Quat);
const BUDGET: Duration = Duration::from_millis(5);
// All non-uniform moving atlas maps must share the frame budget, including
// animated vertex and mixed-UV maps that never sample the environment.
pub(super) fn scheduled(environment: bool, moving: bool, uniform: bool) -> bool {
    !uniform && (environment || moving)
}
#[derive(Default)]
pub(super) struct ProjectionView {
    pose: Pose,
    next: usize,
    pixels: Vec<u8>,
    time: f32,
    refresh: bool,
    dynamic_only: bool,
}
impl ProjectionView {
    pub(super) fn new(pose: Pose) -> Self {
        Self {
            pose,
            next: usize::MAX,
            refresh: true,
            ..default()
        }
    }
    fn restart(&mut self, pose: Pose, time: f32) {
        self.pose = pose;
        self.next = 0;
        self.pixels.clear();
        self.time = time;
        self.refresh = false;
    }
    pub(super) fn advance(
        &mut self,
        surfaces: &Surfaces,
        images: &mut Assets<Image>,
        pose: Pose,
        time: f32,
    ) {
        let changed = self.pose != pose;
        if changed || (self.next == usize::MAX && self.refresh && time - self.time >= 0.05) {
            self.restart(pose, time);
            self.dynamic_only = !changed;
            if changed {
                return;
            }
        }
        if self.next == usize::MAX {
            return;
        }
        let start = Instant::now();
        while self.next < surfaces.0.len() * 5 {
            let index = self.next;
            let Some(slot) = &surfaces.0[index / 5] else {
                self.next += 1;
                continue;
            };
            let (Some(atlas), Some(map)) = (&slot.atlas, &slot.maps[index % 5]) else {
                self.next += 1;
                continue;
            };
            if !scheduled(
                map.plan.environment(),
                map.plan.moving(),
                map.plan.uniform_color(),
            ) {
                self.next += 1;
                continue;
            }
            self.refresh |= map.plan.moving();
            if !map.plan.moving() && (self.dynamic_only || !map.plan.environment()) {
                self.next += 1;
                continue;
            }
            let Some(output) = map.output.as_ref() else {
                self.next += 1;
                continue;
            };
            let side = atlas.side;
            let Some(src) = map
                .inputs
                .iter()
                .map(|h| {
                    let img = images.get(h)?;
                    Some(l2_material::surface::Pixels {
                        width: img.width() as usize,
                        height: img.height() as usize,
                        bytes: img.data.as_deref()?,
                    })
                })
                .collect::<Option<Vec<_>>>()
            else {
                return;
            };
            let elapsed = slot.epoch.map_or(0., |t| (self.time - t).max(0.));
            let stride = side * 4;
            let mut y = self.pixels.len() / stride;
            while y < side {
                if start.elapsed() >= BUDGET {
                    return;
                }
                let end = (y + 4).min(side);
                let Some(rows) =
                    map.plan
                        .project_rows(&src, side, side, self.time, elapsed, y..end, |x, y| {
                            atlas.sample(x, y, pose.0, pose.1)
                        })
                else {
                    self.pixels.clear();
                    self.next += 1;
                    return;
                };
                self.pixels.extend_from_slice(&rows);
                y = end;
            }
            if let Some(mut image) = images.get_mut(output)
                && image.width() as usize == side
                && image.height() as usize == side
                && let Some(data) = image.data.as_mut()
            {
                std::mem::swap(data, &mut self.pixels);
            }
            self.pixels.clear();
            self.next += 1;
            // Leave GPU uploads of subsequent maps for another frame.
            return;
        }
        self.next = usize::MAX;
    }
}
#[test]
fn replacing_pose_discards_incomplete_rows() {
    let mut p = ProjectionView::new((Vec3::ZERO, Quat::IDENTITY));
    p.pixels.resize(1024, 77);
    p.restart((Vec3::X, Quat::IDENTITY), 2.);
    assert!(p.pixels.is_empty());
    assert_eq!(p.next, 0);
    assert_eq!(p.pose.0, Vec3::X);
}

#[test]
fn atlas_budget_includes_moving_non_environment_maps() {
    assert!(scheduled(false, true, false));
    assert!(scheduled(true, false, false));
    assert!(!scheduled(false, false, false));
    assert!(!scheduled(false, true, true));
}
