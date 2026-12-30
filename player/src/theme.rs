use eframe::egui::{self, Color32};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg: Color32,
    pub base: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub primary: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub radius: u8,
    pub blur: bool,
}
fn read(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
fn xdg(key: &str, default: &str) -> PathBuf {
    std::env::var_os(key)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(default))
        .join("serpantinum")
}
fn parse(t: &Value, external: &Value) -> Theme {
    let generated = t["matugen"]
        .as_bool()
        .unwrap_or(t["activePreset"] == "Matugen" || t["theme"] == "matugen");
    let palette = if generated && !external.is_null() {
        external.get("colors").unwrap_or(external)
    } else {
        t.get("colors").or_else(|| t.get("palette")).unwrap_or(t)
    };
    let color = |key: &str, fallback: &str| {
        let v = &palette[key];
        let s = v
            .as_str()
            .or_else(|| v["hex"].as_str())
            .or_else(|| v["color"].as_str())
            .or_else(|| v["default"]["hex"].as_str());
        Color32::from_hex(s.unwrap_or(fallback))
            .unwrap_or_else(|_| Color32::from_hex(fallback).unwrap())
    };
    let blur = t["blurBackground"] == true;
    let liquid = blur && t["blurStyle"] == "liquid";
    let opacity = if liquid {
        0.1
    } else {
        (t["elementOpacity"].as_f64().unwrap_or(100.) / 100.).clamp(0., 1.)
    };
    let base = color("base", "#1e1e2e");
    let text = if liquid {
        Color32::WHITE
    } else {
        color("text", "#cdd6f4")
    };
    Theme {
        base,
        bg: Color32::from_rgba_unmultiplied(
            base.r(),
            base.g(),
            base.b(),
            (opacity * 255.).round() as u8,
        ),
        text,
        muted: if liquid {
            text
        } else {
            color("subtext0", "#a6adc8")
        },
        primary: color("blue", "#89b4fa"),
        surface: color("surface0", "#313244"),
        raised: color("surface1", "#45475a"),
        hover: color("surface2", "#585b70"),
        radius: t["borderRadius"].as_u64().unwrap_or(8).min(48) as u8,
        blur: blur && opacity < 1.,
    }
}

pub struct Shell {
    config: PathBuf,
    colors: PathBuf,
    stamp: Option<[Option<SystemTime>; 2]>,
    next: Instant,
    theme: Theme,
}
pub fn fonts(ctx: &egui::Context) {
    use egui::FontFamily;
    let mut defs = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "Inter",
            include_bytes!("../assets/inter_regular.ttf").as_slice(),
        ),
        (
            "Medium",
            include_bytes!("../assets/inter_medium.ttf").as_slice(),
        ),
        (
            "Semibold",
            include_bytes!("../assets/inter_semibold.ttf").as_slice(),
        ),
    ] {
        defs.font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
        let mut list = defs.families[&FontFamily::Proportional].clone();
        list.insert(0, name.into());
        let family = if name == "Inter" {
            FontFamily::Proportional
        } else {
            FontFamily::Name(name.into())
        };
        defs.families.insert(family, list);
    }
    ctx.set_fonts(defs)
}
impl Shell {
    pub fn new() -> Self {
        let state = xdg("XDG_STATE_HOME", ".local/state");
        Self {
            config: xdg("XDG_CONFIG_HOME", ".config").join("settings.json"),
            colors: state.join("qs_matugen_colors.json"),
            stamp: None,
            next: Instant::now(),
            theme: parse(&Value::Null, &Value::Null),
        }
    }
    pub fn current(&mut self, ctx: &egui::Context) -> Theme {
        if Instant::now() < self.next {
            return self.theme;
        }
        self.next = Instant::now() + Duration::from_secs(2);
        ctx.request_repaint_after(Duration::from_millis(2050));
        let stamps =
            [&self.config, &self.colors].map(|p| p.metadata().and_then(|m| m.modified()).ok());
        if self.stamp == Some(stamps) {
            return self.theme;
        }
        let Some(config) = read(&self.config) else {
            return self.theme;
        };
        let t = &config["theme"];
        self.theme = parse(t, &read(&self.colors).unwrap_or_default());
        self.stamp = Some(stamps);
        let p = self.theme;
        let mut v = if p.base.r() > 128 {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        v.override_text_color = Some(p.text);
        v.selection.bg_fill = p.primary.gamma_multiply(0.32);
        v.selection.stroke = egui::Stroke::new(1_f32, p.text);
        v.text_cursor.stroke.color = p.primary;
        // A blinking caret repeatedly redraws the whole software surface.
        v.text_cursor.blink = false;
        v.window_fill = p.surface;
        v.widgets.inactive.bg_fill = p.surface;
        v.widgets.active.bg_fill = p.raised;
        v.widgets.hovered.bg_fill = p.hover;
        ctx.set_visuals(v);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(if p.blur {
            "RIZE".into()
        } else {
            crate::locale::tr("RIZE · Музыка").into()
        }));
        p
    }
}
#[test]
fn shell_palette() {
    let mut t = serde_json::json!({"matugen":false,"colors":{"base":"#000000","blue":"#ff0000"},"elementOpacity":21,"blurBackground":true,"borderRadius":10});
    let p = parse(&t, &Value::Null);
    assert_eq!(p.bg.a(), 54);
    assert_eq!(p.radius, 10);
    assert_eq!(p.primary, Color32::RED);
    t["colors"] = serde_json::json!({"subtext0":"#ff0000","surface0":"#000000","surface1":"#ffffff","surface2":"#00ff00"});
    let p = parse(&t, &Value::Null);
    assert_eq!(
        [p.muted, p.surface, p.raised, p.hover],
        [Color32::RED, Color32::BLACK, Color32::WHITE, Color32::GREEN]
    );
    t["matugen"] = true.into();
    t["blurStyle"] = "liquid".into();
    let p = parse(&t, &serde_json::json!({"blue":"#00ff00"}));
    assert_eq!(p.bg.a(), 26);
    assert_eq!(p.primary, Color32::GREEN);
}

pub fn language() -> Option<String> {
    let config = read(&xdg("XDG_CONFIG_HOME", ".config").join("settings.json"))?;
    Some(config["general"]["language"].as_str()?.to_owned())
}
