#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Faxina: devolve o espaço que as ferramentas de desenvolvimento ocupam no disco.
mod cli;
mod icons;
mod lang;
mod map;
mod memory;
mod record;
mod scenes;
mod state;
#[cfg(test)]
mod tests;
mod theme;
mod ui;
mod update;

use lang::Lang;
use rune::prefs::Prefs;
use rune::{
    App, AppSpec, CloseResponse, Taskbar, TaskbarProgress, Titlebar, WindowHandle, WindowPlacement,
};
use state::{Signal, State};

const APP_ID: &str = "dev.faxina.app";
type SavedPlacement = (
    (i32, i32),
    (u32, u32),
    f64,
    bool,
    Option<((i32, i32), (u32, u32))>,
);

fn main() {
    // Os processos do check-up são este mesmo executável e só existem para acabar. Antes de tudo: quanto menos fizerem, melhor.
    if faxina_core::disk::checkup::run_child_if_asked() {
        return;
    }
    // O mesmo executável serve de ajudante elevado: só lê o índice do disco e sai.
    if faxina_core::disk::elevate::run_helper_if_asked() {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Antes de tudo o que é da janela: funciona com o app aberto e não o traz para a frente.
    if cli::asked(&args) {
        let system = Lang::from_system(&rune::system_languages());
        std::process::exit(cli::run(&args, &cli::saved(APP_ID), system));
    }
    rune::set_app_id(APP_ID);
    // O icon.ico do executável, que tem um desenho próprio para cada tamanho.
    rune::set_app_icon_resource(1);
    let headless = rune::is_headless();
    if !headless && !rune::single_instance(APP_ID) {
        return;
    }
    if !headless {
        // O instalador procura este nome (AppMutex em scripts/setup.iss) e espera a janela fechar.
        // Fica aberto de propósito: o Windows o solta quando o processo acaba.
        unsafe {
            windows_sys::Win32::System::Threading::CreateMutexW(
                std::ptr::null(),
                0,
                windows_sys::w!("dev.faxina.app"),
            )
        };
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
    if let Some(dir) = state.records() {
        record::log_crashes(dir);
    }
    state::system_labels(state.lang);
    let (scheme, place) = (state.scheme, state.prefs.get::<SavedPlacement>("janela"));

    let app = App::new(AppSpec {
        // Cabe em Full HD com escala de 200%, e o tamanho inicial, com 150%.
        min_size: Some(ui::SMALLEST),
        families: ("Segoe UI Variable Text, Segoe UI, Inter", "ui-monospace"),
        scenes: scenes::ALL,
        on_key: Some(ui::on_key),
        ..AppSpec::without_init("Faxina", (1080.0, 660.0), ui::view)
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
        .on_ready(move |window| {
            let window = window.clone();
            ready.update(move |s, tx| {
                if !headless {
                    // Antes da análise, que já começa acesa na barra de tarefas.
                    s.taskbar = Some(Box::new(move |now| show_on_taskbar(&window, now)));
                    s.check_for_update();
                }
                s.analyze(tx);
            })
        })
        .on_close_request(|s: &mut State, _| {
            if s.can_close() {
                CloseResponse::Close
            } else {
                CloseResponse::Defer
            }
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

fn show_on_taskbar(window: &WindowHandle, now: Signal) {
    let bar = match now {
        Signal::Busy => TaskbarProgress::Busy,
        Signal::Idle | Signal::Done => TaskbarProgress::None,
    };
    window.set_taskbar(Taskbar::new().progress(bar));
    // Com o Faxina na frente ou o Não incomodar ligado, o botão não pisca.
    window.flash(now == Signal::Done);
}
