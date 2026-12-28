use crate::mpv::{AMB_GRID_W, LiveAmbientSnapshot, MpvPlayer};
use crate::theme;
use crate::ui::TabGlow;
use egui::{Color32, Context, Id, Mesh, Rect, Shape, vec2};

type Pair = [Color32; 2];

pub(super) fn enabled(mode: TabGlow, active: bool) -> bool {
    mode == TabGlow::All || (active && mode == TabGlow::Active)
}

fn sample(grid: &[[u8; 3]], width: usize) -> Pair {
    let mut sum = [[0f32; 3]; 2];
    for (i, pixel) in grid.iter().enumerate() {
        let side = usize::from(i % width >= width / 2);
        for (value, channel) in sum[side].iter_mut().zip(pixel) {
            *value += *channel as f32;
        }
    }
    sum.map(|rgb| {
        // Lift dark scenes gently and keep bright scenes below the text luminance.
        let peak = rgb
            .into_iter()
            .fold(0.0, f32::max)
            .max(grid.len() as f32 * 20.0);
        let [r, g, b] = rgb.map(|v| (v * 215.0 / peak) as u8);
        Color32::from_rgb(r, g, b)
    })
}

pub(in crate::ui) fn remember_art(ctx: &Context, video_id: &str, palette: &[[u8; 3]; 4]) {
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<Vec<(Id, Pair)>>(Id::unique("tab_art"));
        let key = Id::unique(("video", video_id));
        cache.retain(|(id, _)| *id != key);
        if cache.len() >= 16 {
            cache.remove(0);
        }
        cache.push((key, sample(palette, 2)));
    });
}

fn colors(ctx: &Context, id: &str, player: Option<&MpvPlayer>) -> Pair {
    let key = Id::unique(("video", id));
    if let Some(LiveAmbientSnapshot { grid, .. }) =
        player.and_then(MpvPlayer::live_ambient_snapshot)
    {
        return sample(&grid, AMB_GRID_W);
    }
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<(Id, Pair)>>(Id::unique("tab_art"))
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, p)| *p)
    })
    .unwrap_or_else(|| [theme::yt_red_or_accent(); 2])
}

pub(super) fn paint(
    ctx: &Context,
    rect: Rect,
    index: usize,
    id: &str,
    player: Option<&MpvPlayer>,
    playing: bool,
    active: bool,
) -> Shape {
    let key = Id::unique(("tab_light", index));
    let opacity = ctx.animate_bool_with_time(key, playing, 0.32);
    let base = if active {
        theme::chip_hover()
    } else {
        Color32::TRANSPARENT
    };
    if opacity <= 0.0 {
        return Shape::rect_filled(rect, 8.0, base);
    }
    let pair = colors(ctx, id, player);
    let strength =
        opacity * if theme::is_dark() { 1.0 } else { 0.72 } * if active { 1.0 } else { 0.70 };
    let mut mesh = Mesh::default();
    let tint = |x: f32| theme::lerp_color(pair[0], pair[1], (x - rect.left()) / rect.width());
    let glass = |x| {
        let color = tint(x);
        if active {
            theme::lerp_color(base, color, 0.28 * strength)
        } else {
            color.gamma_multiply(0.27 * strength)
        }
    };
    // Shared corner centers keep the glass and soft shadow concentric. Draw the
    // whole gradient behind the label in one mesh without a blur texture.
    mesh.colored_vertex(rect.center(), glass(rect.center().x));
    const N: u32 = 24;
    let inner = rect.shrink(8.0);
    for (ring, (spread, alpha)) in [
        (-0.5_f32, 0.0),
        (0.5, 0.32),
        (3.0, 0.17),
        (6.0, 0.055),
        (10.0, 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        let start = 1 + ring as u32 * N;
        for (corner, center) in [
            inner.right_bottom(),
            inner.left_bottom(),
            inner.left_top(),
            inner.right_top(),
        ]
        .into_iter()
        .enumerate()
        {
            for step in 0..6 {
                let angle = (corner as f32 + step as f32 / 5.0) * std::f32::consts::FRAC_PI_2;
                let p = center
                    + vec2(angle.cos(), angle.sin()) * (8.0 + spread)
                    + vec2(0.0, spread.max(0.0) * 0.15);
                let color = if ring == 0 {
                    glass(p.x)
                } else {
                    tint(p.x).gamma_multiply(strength * alpha)
                };
                mesh.colored_vertex(p, color);
            }
        }
        for i in 0..N {
            let a = start + i;
            let b = start + (i + 1) % N;
            if ring == 0 {
                mesh.add_triangle(0, a, b);
            } else {
                mesh.add_triangle(a - N, a, b);
                mesh.add_triangle(a - N, b, b - N);
            }
        }
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_glow_preferences_migrate_without_enabling_disabled_effects() {
        assert_eq!(TabGlow::from_legacy(false), TabGlow::Off);
        assert_eq!(TabGlow::from_legacy(true), TabGlow::Active);
        for mode in [TabGlow::Active, TabGlow::All, TabGlow::Border, TabGlow::Off] {
            let json = serde_json::to_string(&mode).unwrap();
            assert_eq!(serde_json::from_str::<TabGlow>(&json).unwrap(), mode);
        }
    }
    #[test]
    fn ambient_scope_keeps_background_tabs_quiet_by_default() {
        assert!(enabled(TabGlow::default(), true));
        assert!(!enabled(TabGlow::default(), false));
        assert!(enabled(TabGlow::All, false));
        for mode in [TabGlow::Off, TabGlow::Border] {
            assert!(!enabled(mode, true));
            assert!(!enabled(mode, false));
        }
    }
    #[test]
    fn ambient_samples_the_two_sides_independently() {
        let pair = sample(&[[200, 0, 0], [0, 0, 200], [150, 0, 0], [0, 0, 150]], 2);
        assert_eq!(
            pair,
            [Color32::from_rgb(215, 0, 0), Color32::from_rgb(0, 0, 215)]
        );
    }
}
