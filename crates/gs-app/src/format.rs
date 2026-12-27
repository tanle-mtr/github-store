use slint::Color;

pub fn fmt_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.1}w", n as f64 / 10_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

pub fn fmt_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", b / (1024.0 * 1024.0 * 1024.0))
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / (1024.0 * 1024.0))
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn fmt_speed(bps: f64) -> String {
    if bps <= 0.0 {
        return String::new();
    }
    let b = bps;
    if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", b / (1024.0 * 1024.0))
    } else if b >= 1024.0 {
        format!("{:.0} KB/s", b / 1024.0)
    } else {
        format!("{:.0} B/s", b)
    }
}

pub fn fmt_date(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 10 {
        s[..10].replace('-', "-")
    } else {
        s.to_string()
    }
}

pub fn initials(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect();
    if cleaned.is_empty() {
        "GS".to_string()
    } else {
        cleaned.to_uppercase()
    }
}

pub fn lang_color(lang: &str) -> Color {
    let l = lang.to_lowercase();
    let rgb = match l.as_str() {
        "rust" => (222, 165, 132),
        "python" => (53, 114, 165),
        "javascript" | "typescript" => (241, 224, 90),
        "c" => (85, 85, 85),
        "c++" => (243, 75, 125),
        "c#" => (23, 134, 28),
        "go" => (0, 173, 216),
        "java" | "kotlin" => (183, 106, 61),
        "dart" => (0, 139, 139),
        "swift" => (240, 81, 56),
        "vue" => (65, 184, 131),
        "shell" => (137, 224, 81),
        "lua" => (0, 0, 128),
        _ => (138, 180, 248),
    };
    Color::from_rgb_u8(rgb.0, rgb.1, rgb.2)
}

pub fn avatar_bg(seed: &str) -> Color {
    let palette = [
        (40, 72, 112),
        (62, 44, 98),
        (30, 84, 70),
        (104, 56, 48),
        (88, 66, 32),
        (44, 74, 96),
        (96, 44, 76),
    ];
    let hash = seed
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    let (r, g, b) = palette[(hash as usize) % palette.len()];
    Color::from_rgb_u8(r, g, b)
}
