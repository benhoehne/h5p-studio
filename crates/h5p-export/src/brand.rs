use crate::{ExportError, Result};

type Rgb = [f64; 3];

const WHITE: Rgb = [255.0, 255.0, 255.0];
const BLACK: Rgb = [0.0, 0.0, 0.0];
const CORE_TEXT_PRIMARY: Rgb = [16.0, 23.0, 41.0];

pub fn parse_hex_color(value: &str) -> Result<Rgb> {
    let trimmed = value.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let expanded = match hex.len() {
        3 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            let mut s = String::with_capacity(6);
            for ch in hex.chars() {
                s.push(ch);
                s.push(ch);
            }
            s
        }
        6 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => hex.to_string(),
        _ => {
            return Err(ExportError::InvalidOption(format!(
                "\"{value}\" is not a valid hex color like #0d7f86"
            )));
        }
    };

    let r = u8::from_str_radix(&expanded[0..2], 16).unwrap_or(0) as f64;
    let g = u8::from_str_radix(&expanded[2..4], 16).unwrap_or(0) as f64;
    let b = u8::from_str_radix(&expanded[4..6], 16).unwrap_or(0) as f64;
    Ok([r, g, b])
}

fn to_hex(rgb: Rgb) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        rgb[0].round().clamp(0.0, 255.0) as u8,
        rgb[1].round().clamp(0.0, 255.0) as u8,
        rgb[2].round().clamp(0.0, 255.0) as u8,
    )
}

fn mix(color: Rgb, other: Rgb, amount: f64) -> Rgb {
    [
        color[0] + (other[0] - color[0]) * amount,
        color[1] + (other[1] - color[1]) * amount,
        color[2] + (other[2] - color[2]) * amount,
    ]
}

fn channel_luminance(v: f64) -> f64 {
    let c = v / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(rgb: Rgb) -> f64 {
    0.2126 * channel_luminance(rgb[0])
        + 0.7152 * channel_luminance(rgb[1])
        + 0.0722 * channel_luminance(rgb[2])
}

pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn darken_until(color: Rgb, background: Rgb, ratio: f64) -> Rgb {
    let mut result = color;
    let mut step = 1u32;
    while contrast_ratio(result, background) < ratio {
        let amount = ((step as f64) * 0.05).min(1.0);
        result = mix(color, BLACK, amount);
        if amount >= 1.0 {
            break;
        }
        step += 1;
    }
    result
}

/// Generates the 16 Core 1.28 `--h5p-theme-*` color variables from a single brand color,
/// matching `h5p-export-cli/src/brand.ts` with WCAG contrast >= 4.5 for button and text colors.
pub fn brand_variables(color: &str) -> Result<Vec<(&'static str, String)>> {
    let base = parse_hex_color(color)?;
    let secondary = mix(base, WHITE, 0.88);
    let secondary_text = darken_until(mix(base, BLACK, 0.35), secondary, 4.5);
    let on_base = if contrast_ratio(base, WHITE) >= 4.5 {
        WHITE
    } else if contrast_ratio(base, CORE_TEXT_PRIMARY) >= 4.5 {
        CORE_TEXT_PRIMARY
    } else {
        BLACK
    };

    Ok(vec![
        ("main-cta-base", to_hex(base)),
        ("main-cta-light", to_hex(mix(base, WHITE, 0.12))),
        ("main-cta-dark", to_hex(mix(base, BLACK, 0.15))),
        ("contrast-cta", to_hex(on_base)),
        ("contrast-cta-white", to_hex(darken_until(base, WHITE, 4.5))),
        ("secondary-cta-base", to_hex(secondary)),
        ("secondary-cta-light", to_hex(mix(base, WHITE, 0.94))),
        ("secondary-cta-dark", to_hex(mix(base, WHITE, 0.80))),
        ("secondary-contrast-cta", to_hex(secondary_text)),
        ("secondary-contrast-cta-hover", to_hex(WHITE)),
        ("alternative-base", to_hex(mix(base, WHITE, 0.93))),
        ("alternative-light", to_hex(mix(base, WHITE, 0.96))),
        ("alternative-dark", to_hex(mix(base, WHITE, 0.87))),
        ("alternative-darker", to_hex(mix(base, WHITE, 0.80))),
        ("background", to_hex(mix(base, WHITE, 0.97))),
        ("focus", to_hex(base)),
    ])
}

fn check_font(font: &str) -> Result<&str> {
    let trimmed = font.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| matches!(c, ';' | '{' | '}' | '<' | '>' | '\\'))
    {
        return Err(ExportError::InvalidOption(format!(
            "\"{font}\" is not a valid CSS font-family"
        )));
    }
    Ok(trimmed)
}

/// Generates the brand CSS override block for Core 1.28, or `Ok(None)` when neither color nor font is set.
pub fn brand_css(color: Option<&str>, font: Option<&str>) -> Result<Option<String>> {
    let color = color.map(str::trim).filter(|s| !s.is_empty());
    let font = font.map(str::trim).filter(|s| !s.is_empty());
    if color.is_none() && font.is_none() {
        return Ok(None);
    }

    let font_val = check_font(font.unwrap_or("inherit"))?;
    let mut lines = Vec::new();
    lines.push(":root {".to_string());
    if let Some(c) = color {
        for (name, val) in brand_variables(c)? {
            lines.push(format!("  --h5p-theme-{name}: {val};"));
        }
    }
    lines.push(format!("  --h5p-theme-font-name: {font_val};"));
    lines.push("}".to_string());

    if font_val != "inherit" {
        lines.push(format!(
            "html.h5p-iframe, html.h5p-iframe > body {{ font-family: {font_val}; }}"
        ));
    } else {
        lines.push(".h5p-theme .h5p-content { font-family: inherit; }".to_string());
    }
    lines.push(
        ".h5p-content input, .h5p-content textarea, .h5p-content select, .h5p-content button { font-family: inherit; }"
            .to_string(),
    );

    Ok(Some(format!("{}\n", lines.join("\n"))))
}
