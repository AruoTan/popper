use cpui::{Bitmap, Color, IconName, Theme, Ui};
use std::sync::OnceLock;

pub fn themes(settings: &popper_core::models::PublicSettings) -> (Theme, Theme) {
    let style = |base: Theme| {
        let dark = base.is_dark();
        let c = |light, night| Color::hex(if dark { night } else { light });
        let ink = c(0x111827, 0xffffff);
        let accent = c(0x356ae6, 0x739eff);
        let muted = c(0xeef1f5, 0x2a2e37);
        let foreground = c(0x17191d, 0xf2f3f5);
        Theme {
            background: c(0xf5f6f8, 0x15171b),
            surface: c(0xffffff, 0x21242b),
            foreground,
            muted,
            muted_foreground: c(0x626874, 0xb0b5bf),
            secondary: muted,
            secondary_foreground: foreground,
            border: ink.alpha(0.10),
            border_strong: ink.alpha(if dark { 0.20 } else { 0.18 }),
            accent_hover: c(0x2859cc, 0x8cb0ff),
            accent_active: c(0x1f4ab3, 0x5988ee),
            accent_foreground: c(0xffffff, 0x101828),
            success: c(0x1f8a52, 0x62d198),
            warning: c(0xb06e14, 0xf0bc68),
            danger: c(0xd13b3b, 0xff7d7d),
            danger_hover: c(0xbd3030, 0xff9696),
            danger_active: c(0xa52a2a, 0xe66464),
            radius_sm: 7.,
            radius: 10.,
            radius_lg: 14.,
            shadow: c(0x141923, 0).alpha(if dark { 0.30 } else { 0.12 }),
            ..base
                .compact()
                .with_font_size(settings.result.font_size as f32)
                .with_accent(accent)
        }
    };
    (style(Theme::light()), style(Theme::dark()))
}

pub fn popper_logo() -> Option<&'static Bitmap> {
    static LOGO: OnceLock<Option<Bitmap>> = OnceLock::new();
    LOGO.get_or_init(|| Bitmap::from_png(crate::platform::ICON).ok())
        .as_ref()
}
pub fn popper_icon(ui: &mut Ui<'_>, size: f32) {
    if let Some(logo) = popper_logo() {
        ui.image(logo).w(size).h(size);
    } else {
        ui.icon(IconName::Star).size(size);
    }
}
#[derive(Clone, Copy)]
pub enum PillTone {
    Accent,
    Success,
    Warning,
    Danger,
    Neutral,
}
impl PillTone {
    fn color(self, t: &Theme) -> Color {
        match self {
            Self::Accent => t.accent,
            Self::Success => t.success,
            Self::Warning => t.warning,
            Self::Danger => t.danger,
            Self::Neutral => t.muted_foreground,
        }
    }
}
pub fn pill(ui: &mut Ui<'_>, text: &str, tone: PillTone) {
    let t = ui.theme();
    let color = tone.color(&t);
    let ink = if t.is_dark() {
        color
    } else {
        color.mix(t.foreground, 0.18)
    };
    ui.row()
        .px(7)
        .py(2)
        .rounded(12)
        .bg(color.alpha(if t.is_dark() { 0.15 } else { 0.09 }))
        .border(1., color.alpha(0.19))
        .children(|ui| {
            ui.text(text).text_sm().font_semibold().text_color(ink);
        });
}
pub fn icon_well(ui: &mut Ui<'_>, icon: IconName, tone: PillTone, size: f32) {
    let t = ui.theme();
    let color = tone.color(&t);
    let side = (size * 0.58).min(19.);
    ui.row()
        .w(size)
        .h(size)
        .items_center()
        .justify_center()
        .rounded(size * 0.29)
        .bg(color.alpha(if t.is_dark() { 0.16 } else { 0.10 }))
        .children(|ui| {
            ui.icon(icon).size(side).text_color(color);
        });
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas_bg: Color,
    pub card_bg: Color,
    pub inset_bg: Color,
    pub header_bg: Color,
    pub accent_soft: Color,
    pub accent_border: Color,
    pub hover_bg: Color,
    pub active_bg: Color,
    pub code_header_bg: Color,
    pub code_bg: Color,
    pub user_bubble_bg: Color,
    pub user_bubble_border: Color,
}
pub fn palette(ui: &Ui<'_>) -> Palette {
    let t = ui.theme();
    let dark = t.is_dark();
    let c = |light, night| Color::hex(if dark { night } else { light });
    Palette {
        canvas_bg: t.background,
        card_bg: t.surface,
        inset_bg: c(0xe9edf2, 0x1b1f25),
        header_bg: c(0xf0f2f5, 0x282c35),
        accent_soft: t.accent.alpha(if dark { 0.15 } else { 0.12 }),
        accent_border: t.accent.alpha(0.38),
        hover_bg: t.foreground.alpha(if dark { 0.09 } else { 0.055 }),
        active_bg: t.accent.alpha(0.18),
        code_header_bg: c(0xe6ebf2, 0x303542),
        code_bg: c(0xf5f7fa, 0x191c22),
        user_bubble_bg: t.surface.mix(t.accent, if dark { 0.18 } else { 0.10 }),
        user_bubble_border: t.accent.alpha(0.24),
    }
}
