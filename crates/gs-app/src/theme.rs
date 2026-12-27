use slint::Color;
use slint::ComponentHandle;

use crate::strings_gen::apply_strings;
use crate::Theme;
use gs_domain::{Language, ThemeMode};

fn hex_rgb(hex: &str) -> (u8, u8, u8) {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(168);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(199);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(250);
        (r, g, b)
    } else {
        (168, 199, 250)
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb_u8(r, g, b)
}

fn mix(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> Color {
    let clamp = |v: f32| v.clamp(0.0, 255.0) as u8;
    rgb(
        clamp(a.0 as f32 + (b.0 as f32 - a.0 as f32) * t),
        clamp(a.1 as f32 + (b.1 as f32 - a.1 as f32) * t),
        clamp(a.2 as f32 + (b.2 as f32 - a.2 as f32) * t),
    )
}

pub fn apply_all_theme(
    ui: &crate::AppWindow,
    mode: ThemeMode,
    accent_hex: &str,
    lang: Language,
    reduce_anim: bool,
) {
    apply_strings(ui, lang);

    let accent = hex_rgb(accent_hex);
    let white = (255u8, 255u8, 255u8);
    let black = (0u8, 0u8, 0u8);

    let t = ui.global::<Theme>();
    let effective_mode = match mode {
        ThemeMode::Light => 0,
        ThemeMode::Dark => 1,
        ThemeMode::Amoled => 2,
        ThemeMode::System => 1,
    };
    t.set_mode(effective_mode);
    t.set_anim_dur(if reduce_anim { 0 } else { 160 });

    match effective_mode {
        0 => {
            // Light Material 3
            let base_bg = mix((246, 247, 252), accent, 0.04);
            let bg_rgb = (246, 247, 252);
            let primary_soft = mix((235, 238, 250), accent, 0.16);
            let primary = mix(accent, (40, 40, 60), 0.18);
            let on_primary_soft = mix(accent, (20, 20, 35), 0.48);

            t.set_bg(base_bg);
            t.set_sidebar(mix((240, 242, 249), accent, 0.05));
            t.set_surface(rgb(255, 255, 255));
            t.set_surface2(mix(bg_rgb, (225, 228, 240), 0.5));
            t.set_surface3(mix(bg_rgb, (210, 214, 228), 0.5));
            t.set_card(rgb(255, 255, 255));
            t.set_card_hover(mix((255, 255, 255), accent, 0.06));
            t.set_border(mix((222, 225, 235), accent, 0.05));
            t.set_text(rgb(24, 26, 34));
            t.set_text2(rgb(64, 69, 84));
            t.set_muted(rgb(108, 114, 130));
            t.set_primary(primary);
            t.set_on_primary(rgb(255, 255, 255));
            t.set_primary_soft(primary_soft);
            t.set_on_primary_soft(on_primary_soft);
            t.set_accent(primary);
            t.set_success(rgb(22, 128, 70));
            t.set_success_soft(rgb(216, 244, 226));
            t.set_warning(rgb(150, 98, 0));
            t.set_warning_soft(rgb(253, 239, 205));
            t.set_danger(rgb(186, 36, 30));
            t.set_danger_soft(rgb(252, 224, 222));
            t.set_star(rgb(214, 148, 0));
            t.set_overlay(Color::from_argb_u8(0x55, 0, 0, 0));
            t.set_code_bg(mix((235, 238, 245), accent, 0.04));
            t.set_code_fg(rgb(35, 40, 60));
        }
        2 => {
            // AMOLED pure black
            t.set_bg(rgb(0, 0, 0));
            t.set_sidebar(rgb(4, 4, 6));
            t.set_surface(rgb(14, 15, 18));
            t.set_surface2(rgb(24, 26, 31));
            t.set_surface3(rgb(34, 37, 45));
            t.set_card(rgb(12, 13, 16));
            t.set_card_hover(rgb(22, 24, 30));
            t.set_border(rgb(30, 33, 42));
            t.set_text(rgb(235, 237, 245));
            t.set_text2(rgb(182, 187, 202));
            t.set_muted(rgb(132, 138, 155));
            t.set_primary(mix(accent, white, 0.62));
            t.set_on_primary(mix(accent, black, 0.85));
            t.set_primary_soft(mix(black, accent, 0.24));
            t.set_on_primary_soft(mix(accent, white, 0.78));
            t.set_accent(mix(accent, white, 0.62));
            t.set_success(rgb(123, 216, 164));
            t.set_success_soft(rgb(20, 50, 34));
            t.set_warning(rgb(244, 196, 106));
            t.set_warning_soft(rgb(52, 38, 10));
            t.set_danger(rgb(255, 138, 128));
            t.set_danger_soft(rgb(56, 22, 20));
            t.set_star(rgb(246, 196, 83));
            t.set_overlay(Color::from_argb_u8(0x99, 0, 0, 0));
            t.set_code_bg(rgb(8, 9, 12));
            t.set_code_fg(rgb(200, 211, 245));

            let _primary = mix(accent, white, 0.62);
            let _on_primary = mix(accent, black, 0.85);
        }
        _ => {
            // Dark Material 3
            let base_bg = mix((20, 22, 29), accent, 0.03);
            let primary = mix(accent, white, 0.6);
            let on_primary = mix(accent, black, 0.82);
            t.set_bg(base_bg);
            t.set_sidebar(mix((24, 26, 35), accent, 0.04));
            t.set_surface(mix((28, 30, 40), accent, 0.03));
            t.set_surface2(mix((36, 39, 52), accent, 0.04));
            t.set_surface3(mix((46, 50, 66), accent, 0.05));
            t.set_card(mix((31, 34, 46), accent, 0.03));
            t.set_card_hover(mix((40, 44, 60), accent, 0.05));
            t.set_border(mix((46, 51, 69), accent, 0.04));
            t.set_text(rgb(232, 234, 242));
            t.set_text2(rgb(183, 188, 203));
            t.set_muted(rgb(139, 145, 165));
            t.set_primary(primary);
            t.set_on_primary(on_primary);
            t.set_primary_soft(mix((40, 62, 96), accent, 0.28));
            t.set_on_primary_soft(mix(accent, white, 0.8));
            t.set_accent(primary);
            t.set_success(rgb(123, 216, 164));
            t.set_success_soft(rgb(23, 64, 44));
            t.set_warning(rgb(244, 196, 106));
            t.set_warning_soft(rgb(69, 51, 15));
            t.set_danger(rgb(255, 138, 128));
            t.set_danger_soft(rgb(74, 31, 29));
            t.set_star(rgb(246, 196, 83));
            t.set_overlay(Color::from_argb_u8(0x99, 0, 0, 0));
            t.set_code_bg(rgb(18, 20, 28));
            t.set_code_fg(rgb(200, 211, 245));
        }
    }
}
