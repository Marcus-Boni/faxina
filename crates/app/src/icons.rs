//! Ícones próprios, traço 1,5 em grade de 24, no estilo do Lucide.
use rune::Icon;
macro_rules! icon { ($n:ident, $id:literal, $body:literal) => {
    pub static $n: Icon = Icon { name: $id, view: 24.0, body: concat!(r#"<g fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"#, $body, "</g>") };
} }
/// A marca, na grade de 32 do quadrado azul: é o desenho de `assets/icon-small.svg`.
pub static BRAND: Icon = Icon {
    name: "fx-brand",
    view: 32.0,
    body: r#"<g fill="currentColor" transform="translate(17.800 14.200) rotate(45) scale(.95) translate(-16 -14.500)"><rect x="14" y="1.500" width="4" height="13" rx="1.500"/><path d="M11 11.500h10V15H11z"/><path d="M11 17h10l3.600 9.500H7.400z"/></g>"#,
};
icon!(
    CHECKS,
    "fx-checks",
    r#"<path d="M3.500 6.500 5 8l3-3.500M3.500 16.500 5 18l3-3.500M12 6.500h8.500M12 16.500h8.500"/>"#
);
icon!(
    PIE,
    "fx-pie",
    r#"<path d="M21 12a9 9 0 1 1-9-9v9z"/><path d="M16 3.900A9 9 0 0 1 20.100 8"/>"#
);
icon!(PULSE, "fx-pulse", r#"<path d="M3 12h4l3-8 4 16 3-8h4"/>"#);
icon!(
    SLIDERS,
    "fx-sliders",
    r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#
);
icon!(
    SHIELD,
    "fx-shield",
    r#"<path d="M12 3l7 3v5c0 4.500-3 8-7 10-4-2-7-5.500-7-10V6z"/>"#
);
icon!(
    REFRESH,
    "fx-refresh",
    r#"<path d="M20 11a8 8 0 0 0-14.300-4L3 9.500M3 4v5.500h5.500M4 13a8 8 0 0 0 14.300 4l2.700-2.500M21 20v-5.500h-5.500"/>"#
);
icon!(
    TRASH,
    "fx-trash",
    r#"<path d="M4 6.500h16M9 6.500V4h6v2.500M6.500 6.500l.8 13.500h9.400l.8-13.500M10 10.500v6M14 10.500v6"/>"#
);
icon!(
    REVEAL,
    "fx-reveal",
    r#"<path d="M14 4h6v6M20 4l-8.500 8.500M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>"#
);
icon!(
    BOLT,
    "fx-bolt",
    r#"<path d="M13 3 5 13.500h6L10 21l8.500-11H12.500z"/>"#
);
