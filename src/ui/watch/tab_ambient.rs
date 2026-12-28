use crate::mpv::{AMB_GRID_W, LiveAmbientSnapshot, MpvPlayer};
use crate::theme;
use crate::ui::{TabGlow, TabStyle};
use egui::{Color32, Context, Id, Mesh, Rect, Shape, vec2};

type Pair = [Color32; 2];

pub(super) fn enabled(mode: TabGlow, active: bool) -> bool {
    mode.enabled && (active || mode.all_playing)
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
        // Averaging a whole half-frame tends to wash out its color.
        // Expand chroma around the brightest channel, keeping neutral frames neutral.
        let brightest = rgb.into_iter().fold(0.0, f32::max);
        let [r, g, b] =
            rgb.map(|v| ((brightest - 1.75 * (brightest - v)) * 255.0 / peak).round() as u8);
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
    options: TabGlow,
) -> Shape {
    let key = Id::unique(("tab_light", index));
    let opacity = ctx.animate_bool_with_time(key, playing, 0.32);
    let pair = if opacity > 0.0 {
        colors(ctx, id, player)
    } else {
        [Color32::TRANSPARENT; 2]
    };
    surface(rect, active, opacity, pair, options)
}

pub(in crate::ui) fn surface(
    rect: Rect,
    active: bool,
    opacity: f32,
    pair: Pair,
    options: TabGlow,
) -> Shape {
    let base = if active {
        theme::chip_hover()
    } else {
        Color32::TRANSPARENT
    };
    if opacity <= 0.0 {
        return Shape::rect_filled(rect, 8.0, base);
    }
    let style = options.style;
    let strength = opacity * options.intensity as f32 / 65.0
        * if theme::is_dark() { 1.0 } else { 0.72 }
        * if active { 1.0 } else { 0.70 };
    let mut mesh = Mesh::default();
    let tint = |x: f32| theme::lerp_color(pair[0], pair[1], (x - rect.left()) / rect.width());
    let fill = |p: egui::Pos2| {
        let y = ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let color = tint(p.x);
        let amount = match style {
            TabStyle::Glass => {
                // Let the existing blurred backdrop show through a milky white layer.
                let frost = theme::lerp_color(color, Color32::WHITE, 0.90);
                let top = (1.0 - y).powi(2);
                let alpha = if theme::is_dark() {
                    (0.17 + 0.21 * top) * strength.min(1.28)
                } else {
                    (0.59 + 0.36 * top) * strength.min(1.0)
                };
                return frost.gamma_multiply(alpha)
                    + base.gamma_multiply((1.0 - opacity) * (1.0 - alpha));
            }
            TabStyle::DropShadow => 0.0,
            TabStyle::BottomBloom => 0.36 * y.powi(4),
            TabStyle::Aurora => 0.38,
        } * strength;
        if active {
            // Keep bright ambient colors outside the label's contrast range.
            let mut bg = theme::lerp_color(base, color, amount);
            let luma = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
            if theme::is_dark() && luma > 99.0 {
                bg = theme::lerp_color(bg, Color32::BLACK, 1.0 - 99.0 / luma);
            } else if !theme::is_dark() && luma < 156.0 {
                bg = theme::lerp_color(bg, Color32::WHITE, (156.0 - luma) / (255.0 - luma));
            }
            bg
        } else if style == TabStyle::DropShadow {
            theme::chip_hover().gamma_multiply((0.76 * strength).min(1.0))
        } else {
            color.gamma_multiply(amount.min(0.29))
        }
    };
    // Shared corner centers keep the glass and soft shadow concentric. Draw the
    // whole gradient behind the label in one mesh without a blur texture.
    mesh.colored_vertex(rect.center(), fill(rect.center()));
    const N: u32 = 24;
    let inner = rect.shrink(8.0);
    for (ring, (spread, alpha)) in [
        (-0.5_f32, 0.0),
        (0.5, 0.46),
        (3.0, 0.29),
        (6.0, 0.11),
        (10.0, 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        if style == TabStyle::Glass && ring > 2 {
            break;
        }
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
                let spread = if style == TabStyle::Glass {
                    [-1.0, -0.25, 0.65][ring]
                } else {
                    spread
                };
                let p = center
                    + vec2(angle.cos(), angle.sin()) * (8.0 + spread)
                    + vec2(0.0, spread.max(0.0) * 0.15);
                let color = if ring == 0 {
                    fill(p)
                } else if style == TabStyle::Glass {
                    if ring == 1 {
                        let top = ((rect.bottom() - p.y) / rect.height()).clamp(0.0, 1.0);
                        Color32::WHITE.gamma_multiply(((0.19 + 0.54 * top) * strength).min(0.95))
                    } else {
                        Color32::TRANSPARENT
                    }
                } else {
                    let weight = match style {
                        TabStyle::Glass => 0.0,
                        TabStyle::Aurora => 1.0,
                        TabStyle::DropShadow => {
                            if p.y > rect.center().y {
                                1.48
                            } else {
                                0.72
                            }
                        }
                        TabStyle::BottomBloom => {
                            let bottom = (p.y - rect.center().y) / (rect.height() * 0.5);
                            1.65 * bottom.clamp(0.0, 1.0).powi(4)
                        }
                    };
                    tint(p.x).gamma_multiply((strength * alpha * weight).min(0.98))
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
    if style == TabStyle::Glass {
        let shadow = egui::epaint::Shadow {
            offset: [0, 2],
            blur: 9,
            spread: 0,
            color: Color32::BLACK.gamma_multiply((0.20 * strength).min(0.32)),
        };
        Shape::Vec(vec![shadow.as_shape(rect, 8.0).into(), Shape::mesh(mesh)])
    } else {
        Shape::mesh(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_modes_restore_independent_scope_and_style() {
        let all = TabGlow::restore(None, Some("all"), false);
        assert!(enabled(all, false));
        assert_eq!(all.style, TabStyle::Aurora);
        assert!(!enabled(TabGlow::restore(None, Some("off"), true), true));
        assert!(!enabled(TabGlow::restore(None, None, false), true));
        assert_eq!(
            TabGlow::restore(None, Some("border"), true),
            TabGlow::default()
        );
    }
    #[test]
    fn tab_scope_is_independent_of_style_and_master_toggle() {
        assert!(enabled(TabGlow::default(), true));
        assert!(!enabled(TabGlow::default(), false));
        for style in [
            TabStyle::DropShadow,
            TabStyle::Glass,
            TabStyle::BottomBloom,
            TabStyle::Aurora,
        ] {
            let mut prefs = TabGlow {
                style,
                all_playing: true,
                intensity: 38,
                ..TabGlow::default()
            };
            let json = serde_json::to_string(&prefs).unwrap();
            assert_eq!(serde_json::from_str::<TabGlow>(&json).unwrap(), prefs);
            assert!(enabled(prefs, false));
            prefs.enabled = false;
            assert!(!enabled(prefs, true));
            assert!(!enabled(prefs, false));
            prefs.enabled = true;
            assert!(enabled(prefs, false));
            assert_eq!(prefs.style, style);
        }
    }
    #[test]
    fn frosted_glass_is_translucent_and_nearly_neutral() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(200.0, 30.0));
        let prefs = TabGlow {
            style: TabStyle::Glass,
            ..TabGlow::default()
        };
        let Shape::Vec(layers) = surface(rect, true, 1.0, [Color32::RED, Color32::BLUE], prefs)
        else {
            panic!("missing shadow")
        };
        let Shape::Mesh(mesh) = &layers[1] else {
            panic!("missing glass")
        };
        assert!(mesh.is_valid());
        let center = mesh.vertices[0].color;
        assert!(center.a() > 0 && center.a() < 255);
        assert!(center.r().abs_diff(center.g()) <= 16);
        assert!(center.b().abs_diff(center.g()) <= 16);
    }

    #[test]
    fn neutral_frames_stay_neutral_and_muted_colors_gain_saturation() {
        let [white, blue] = sample(&[[255, 255, 255], [100, 120, 150]], 2);
        assert_eq!(white, Color32::WHITE);
        assert_eq!(blue.b(), 255);
        assert!(blue.r() < 170 && blue.g() > blue.r());
    }

    #[test]
    fn ambient_samples_the_two_sides_independently() {
        let pair = sample(&[[200, 0, 0], [0, 0, 200], [150, 0, 0], [0, 0, 150]], 2);
        assert_eq!(
            pair,
            [Color32::from_rgb(255, 0, 0), Color32::from_rgb(0, 0, 255)]
        );
    }
}
