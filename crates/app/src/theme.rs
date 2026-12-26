//! Paleta do Faxina (ver DESIGN.md): neutros do shadcn e um único azul.
use rune::{Color, SystemContrast, TextStyle, hex};
use rune_kit::{
    ButtonSkin, ButtonVariant, CheckboxColors, Kit, PaletteFocus, PaletteSeed, Radius,
    SegmentedLook, SwitchLook,
};

fn h(s: &str) -> Color {
    hex(s).expect("cor fixa válida")
}

pub fn kit(dark: bool) -> Kit {
    let seed = if dark {
        PaletteSeed {
            bg: h("#0a0a0a"),
            fg: h("#fafafa"),
            accent: h("#3b82f6"),
        }
    } else {
        PaletteSeed {
            bg: h("#ffffff"),
            fg: h("#0a0a0a"),
            accent: h("#2563eb"),
        }
    };
    let blue = seed.accent;
    let fill = h("#2563eb"); // branco por cima dá 5,2:1 nos dois temas
    let mut k = Kit::from_palette_focus(seed, PaletteFocus::Accent);
    k.c.page = seed.bg;
    k.c.bg_base = seed.bg;
    k.c.bg_deep = h(if dark { "#0f0f0f" } else { "#fafafa" });
    k.c.layer_01 = h(if dark { "#171717" } else { "#ffffff" });
    k.c.layer_02 = h(if dark { "#262626" } else { "#f5f5f5" });
    k.c.border_muted = if dark {
        Color::WHITE.alpha(0.08)
    } else {
        h("#ededed")
    };
    k.c.border_base = if dark {
        Color::WHITE.alpha(0.12)
    } else {
        h("#e5e5e5")
    };
    k.c.text_muted = h(if dark { "#a3a3a3" } else { "#525252" });
    k.c.text_accent = h(if dark { "#60a5fa" } else { "#1d4ed8" });
    k.c.bg_accent = blue;
    // Precisa de 3:1 no fundo: a borda é tudo o que se vê de uma caixa vazia.
    dress(
        k,
        fill,
        Color::WHITE,
        h(if dark { "#737373" } else { "#8a8a8a" }),
    )
}

/// Num tema de contraste do Windows, valem as cores que a pessoa escolheu lá.
pub fn contrast(c: &SystemContrast) -> Kit {
    let seed = PaletteSeed {
        bg: c.window,
        fg: c.text,
        accent: c.highlight,
    };
    let mut k = Kit::from_palette_focus(seed, PaletteFocus::Accent).increased_contrast();
    let p = &mut k.c;
    for ground in [
        &mut p.page,
        &mut p.bg_base,
        &mut p.bg_deep,
        &mut p.layer_01,
        &mut p.layer_02,
    ] {
        *ground = c.window;
    }
    for ink in [
        &mut p.text_base,
        &mut p.text_muted,
        &mut p.text_faint,
        &mut p.text_accent,
        &mut p.icon_base,
        &mut p.icon_muted,
        &mut p.icon_faint,
        &mut p.border_muted,
        &mut p.border_base,
        &mut p.border_strong,
        &mut p.danger.fg,
        &mut p.warning.fg,
        &mut p.success.fg,
    ] {
        *ink = c.text;
    }
    p.bg_accent = c.highlight;
    p.hover = c.text.alpha(0.12);
    let mut k = dress(k, c.highlight, c.highlight_text, c.text);
    // Com o fundo todo de uma cor, a opção marcada precisa da cor de destaque para aparecer.
    k.metrics.segmented_look = Some(SegmentedLook {
        indicator_fill: c.highlight,
        active_ink: c.highlight_text,
        ..SegmentedLook::recessed(&k)
    });
    k
}

/// O que não depende do tema: formas, e a cor cheia dos botões e das caixas marcadas.
fn dress(mut k: Kit, fill: Color, mark: Color, ring: Color) -> Kit {
    k.c.bg_icon_button_contrast = fill;
    k.c.submit_fg = mark;
    k.c.submit_icon = mark;
    k.c.knob = mark;
    k.c.knob_on = mark;
    k.radius = Radius {
        xs: 4.0,
        sm: 6.0,
        md: 8.0,
        lg: 8.0,
        xl: 8.0,
    };
    k.segments_fit_labels = true;
    k.metrics.checkbox = Some(CheckboxColors {
        fill,
        border: fill,
        mark,
        unchecked_border: Some(ring),
        ..CheckboxColors::kit(&k)
    });
    k.metrics.switch_look = Some(SwitchLook::flat(&k));
    k.metrics.segmented_look = Some(SegmentedLook::recessed(&k));
    k
}

/// Parte ocupada da barra do disco.
pub fn used(k: &Kit) -> Color {
    if k.is_increased_contrast() {
        return k.c.text_base;
    }
    h(if k.dark { "#6b6b6b" } else { "#a3a3a3" })
}
/// Trilho: o espaço livre.
pub fn track(k: &Kit) -> Color {
    if k.is_increased_contrast() {
        return k.c.page;
    }
    h(if k.dark { "#303030" } else { "#e2e2e2" })
}

/// Bloco do mapa sob o mouse; `whole` é o azul.
pub fn pointed(k: &Kit, whole: bool) -> Color {
    match (k.is_increased_contrast(), whole) {
        (true, true) => k.c.bg_icon_button_contrast,
        (true, false) => track(k),
        (_, true) => h(PRESSED),
        _ => h(if k.dark { "#3a3a3a" } else { "#d4d4d4" }),
    }
}

const PRESSED: &str = "#1d4ed8";
/// Botão principal, chapado: uma ação azul por tela.
pub fn primary(k: &Kit) -> ButtonSkin {
    flat(k, k.c.bg_icon_button_contrast, h(PRESSED))
}

fn flat(k: &Kit, fill: Color, hover: Color) -> ButtonSkin {
    let own = k.is_increased_contrast();
    let hover = if own { fill } else { hover };
    ButtonSkin::for_variant(k, ButtonVariant::Submit)
        .fill(fill)
        .hover(hover)
        .pressed(hover)
        .ink(k.c.submit_fg)
        .icon(k.c.submit_icon)
        .sheen(None)
        .shadows(vec![])
        .ring(None)
}

/// Botão de apagar de vez. Só aparece na confirmação.
pub fn danger(k: &Kit) -> ButtonSkin {
    if k.is_increased_contrast() {
        return primary(k);
    }
    flat(k, h("#dc2626"), h("#b91c1c"))
}

pub fn title() -> TextStyle {
    TextStyle::new(20.0, 600.0).lh(26.0)
}
pub fn body() -> TextStyle {
    TextStyle::new(14.0, 400.0).lh(20.0)
}
pub fn strong() -> TextStyle {
    TextStyle::new(14.0, 500.0).lh(20.0)
}
pub fn small() -> TextStyle {
    TextStyle::new(12.0, 400.0).lh(16.0)
}
pub fn mono() -> TextStyle {
    TextStyle::new(12.0, 400.0).lh(18.0).mono()
}
/// Algarismos de largura fixa: tamanhos alinham na coluna e não tremem ao mudar.
pub fn num(t: TextStyle) -> TextStyle {
    t.features("'tnum' 1")
}
