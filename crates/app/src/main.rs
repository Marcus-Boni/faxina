#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Faxina: devolve o espaço que as ferramentas de desenvolvimento ocupam no disco.
mod icons;
mod lang;
mod scenes;
mod state;
#[cfg(test)]
mod tests;
mod theme;
mod ui;

use lang::Lang;
use rune::prefs::Prefs;
use rune::{App, AppSpec, CloseResponse, Titlebar, WindowPlacement};
use state::{Flow, State};

const APP_ID: &str = "dev.faxina.app";
type SavedPlacement = (
    (i32, i32),
    (u32, u32),
    f64,
    bool,
    Option<((i32, i32), (u32, u32))>,
);

fn main() {
    // Sem isto o Windows esconde as pastas da nuvem, e apagar nelas apagaria também na nuvem.
    faxina_core::disk::nt::expose_cloud_placeholders();
    // O mesmo executável serve de ajudante elevado: só lê o índice do disco e sai.
    if faxina_core::disk::elevate::run_helper_if_asked() {
        return;
    }
    rune::set_app_id(APP_ID);
    if let Err(e) = rune::set_app_icon(include_bytes!("../assets/icon.png")) {
        eprintln!("ícone: {e}");
    }
    let headless = rune::is_headless();
    if !headless && !rune::single_instance(APP_ID) {
        return;
    }

    let prefs = if headless {
        Prefs::memory()
    } else {
        Prefs::open(APP_ID)
    };
    let system = if headless {
        Lang::Pt
    } else {
        Lang::from_system(&rune::system_languages())
    };
    let state = State::new(prefs, system);
    state::system_labels(state.lang);
    let (scheme, place) = (state.scheme, state.prefs.get::<SavedPlacement>("janela"));

    let app = App::new(AppSpec {
        min_size: Some((860.0, 560.0)),
        families: ("Segoe UI Variable Text, Segoe UI, Inter", "ui-monospace"),
        scenes: scenes::ALL,
        on_key: Some(ui::on_key),
        ..AppSpec::without_init("Faxina", (1080.0, 740.0), ui::view)
    });
    let (handle, ready) = (app.handle(), app.handle());
    let app = app
        .init(move || {
            let mut s = state;
            s.handle = Some(handle);
            s
        })
        .titlebar(Titlebar::new(40.0))
        .color_scheme(scheme)
        .on_placement(|s: &mut State, p, _| {
            s.placement = Some(p);
            false
        })
        .on_ready(move |_| ready.update(|s, tx| s.analyze(tx)))
        .on_close_request(|s: &mut State, _| {
            // Fechar no meio da limpeza: para no próximo arquivo e só então fecha.
            if !matches!(s.flow, Flow::Cleaning(_)) {
                return CloseResponse::Close;
            }
            s.close_when_done = true;
            s.stop();
            CloseResponse::Defer
        })
        .on_quit(|s: &mut State, _| {
            s.stop_everything();
            if let Some(p) = s.placement {
                let v: SavedPlacement =
                    (p.position, p.content_size, p.scale, p.maximized, p.restore);
                s.save("janela", &v);
            }
        });
    match place {
        Some((position, content_size, scale, maximized, restore)) => {
            app.window_placement(WindowPlacement {
                position,
                content_size,
                scale,
                maximized,
                restore,
                ..Default::default()
            })
        }
        None => app.centered(),
    }
    .run();
}
