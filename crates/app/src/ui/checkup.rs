//! Os programas que fecham saem da memória? Quem a usa agora? O que abre com o Windows? Só lê e explica: nada aqui
//! encerra programa nem "libera" memória.
use super::history::line;
use super::{heading, page, para, scroller};
use crate::icons;
use crate::lang::Lang;
use crate::state::{Flow, State};
use crate::theme;
use faxina_core::checkup::{Checkup, TOP, Verdict};
use faxina_core::disk::{checkup::COUNT, memory::Using, startup};
use rune::{El, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Spinner, glyphs};
use std::time::Duration;

pub fn view(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let cleaning = matches!(s.flow, Flow::Cleaning(_));
    let label = if s.checking {
        l.t("Testando…", "Testing…")
    } else if s.checkup.is_some() {
        l.t("Repetir o check-up", "Repeat the checkup")
    } else {
        l.t("Fazer check-up", "Run checkup")
    };
    let go = Button::new(label)
        .skin(theme::primary(k))
        .control_size(ControlSize::ExtraLarge)
        .icon(&icons::PULSE)
        // Continua com o foco: quem usa o teclado repete ou segue daqui.
        .aria_disabled(!s.can_check_up())
        .on_press(|s: &mut State, tx: &mut Tx| s.check_up(tx))
        .build(k)
        .key("go-checkup");
    let beside = if s.checking {
        Some(l.t(
            "Leva alguns segundos, ou mais se o computador estiver ocupado.",
            "Takes a few seconds, or longer if the computer is busy.",
        ))
    } else if cleaning {
        Some(l.t(
            "Espere a limpeza terminar.",
            "Wait for the cleanup to finish.",
        ))
    } else {
        None
    };
    page("checkup").child(scroller(
        k,
        "checkup-list",
        col()
            .w_full()
            .max_w(776.0)
            .pb(28.0)
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(heading(
                        k,
                        l.t("Check-up do computador", "Computer checkup"),
                    ))
                    .child(para(
                        k,
                        match l {
                            Lang::Pt => format!("O Faxina confere se os programas que fecham saem mesmo da memória, quem a está usando agora e o que abre junto com o Windows. No primeiro teste, abre {COUNT} processos pequenos dele mesmo, um de cada vez, e vê se o Windows os solta. Nenhum programa seu é fechado."),
                            Lang::En => format!("Faxina checks whether programs that close really leave memory, what is using it now and what opens with Windows. For the first test, it opens {COUNT} small processes of its own, one at a time, and sees whether Windows lets them go. None of your programs are closed."),
                        },
                    )),
            )
            .child(
                row()
                    .w_full()
                    .pt(16.0)
                    .gap(14.0)
                    .center_y()
                    .child(go)
                    .children(
                        s.checking
                            .then(|| Spinner::new().essential(true).color(k.c.bg_accent).build(k)),
                    )
                    .children(beside.map(|t| para(k, t).key("beside").grow(1.0).min_w(0.0))),
            )
            .children(s.checkup.as_ref().map(|c| result(s, k, c))),
    ))
}

/// O que o teste concluiu, em uma frase e uma explicação.
pub fn outcome(l: Lang, c: &Checkup) -> (&'static str, String) {
    let n = c.stuck.unwrap_or(0);
    match c.verdict() {
        Verdict::Fine => (
            l.t(
                "Os programas que fecham saem da memória",
                "Closed programs leave memory",
            ),
            match l {
                Lang::Pt => format!("Os {COUNT} processos do teste saíram da memória. Este teste não encontrou o problema. Ele não explica outras causas de lentidão."),
                Lang::En => format!("All {COUNT} test processes left memory. This test did not find the problem. It does not explain other causes of slowness."),
            },
        ),
        Verdict::Stuck => (
            l.t(
                "Programas que já fecharam continuam na memória",
                "Closed programs stay in memory",
            ),
            match l {
                Lang::Pt => format!("{n} de {COUNT} processos acabaram e continuam na memória. É um defeito, muitas vezes de driver, e se acumula até o computador ficar lento."),
                Lang::En => format!("{n} of {COUNT} processes ended and are still in memory. This is a defect, often in a driver, and it piles up until the computer gets slow."),
            },
        ),
        Verdict::Unclear => (
            l.t(
                "Ainda não dá para dizer se os programas saem da memória",
                "Too early to tell whether closed programs leave memory",
            ),
            match l {
                Lang::Pt => format!("{n} de {COUNT} ainda não {}. Pode ser passageiro, como o antivírus conferindo. Repita em alguns minutos.", if n == 1 { "saiu" } else { "saíram" }),
                Lang::En => format!("{n} of {COUNT} {} not left yet. It may be temporary, such as the antivirus checking. Repeat in a few minutes.", if n == 1 { "has" } else { "have" }),
            },
        ),
        Verdict::Untested => (
            l.t("Não deu para testar agora", "Could not test now"),
            l.t(
                "O computador pode estar ocupado, ou o antivírus pode ter impedido o teste. Nada foi concluído. Tente de novo em alguns minutos.",
                "The computer may be busy, or the antivirus may have stopped the test. Nothing was concluded. Try again in a few minutes.",
            )
            .into(),
        ),
    }
}

fn result(s: &State, k: &Kit, c: &Checkup) -> El {
    let l = s.lang;
    let (title, what) = outcome(l, c);
    // Âmbar no pior caso: é um aviso com solução, não um susto.
    let (glyph, ink) = match c.verdict() {
        Verdict::Fine => (&glyphs::CIRCLE_CHECK, k.c.success.fg),
        Verdict::Stuck => (&glyphs::WARNING, k.c.warning.fg),
        Verdict::Unclear | Verdict::Untested => (&glyphs::INFO, k.c.text_muted),
    };
    let stuck = c.verdict() == Verdict::Stuck;
    let todo = [
        l.t(
            "Salve seu trabalho e use Reiniciar, não Desligar. Isso devolve a memória.",
            "Save your work and use Restart, not Shut down. That gives the memory back.",
        ),
        l.t(
            "Repita o check-up. Se voltar, atualize o driver de vídeo pelo site do fabricante. É a causa mais comum nos relatos que encontramos, mas não é certeza.",
            "Repeat the checkup. If it comes back, update the graphics driver from the manufacturer's site. It is the most common cause in the reports we found, but it is not certain.",
        ),
        l.t(
            "Se continuar, mostre esta tela para quem cuida do seu computador.",
            "If it continues, show this screen to whoever takes care of your computer.",
        ),
    ];
    let steps = stuck.then(|| {
        col()
            .key("todo")
            .role("list")
            .label(l.t("O que fazer", "What to do"))
            .w_full()
            .pt(4.0)
            .gap(6.0)
            .children(todo.iter().enumerate().map(|(i, t)| {
                row()
                    .key(format!("todo-{i}"))
                    .role("listitem")
                    .w_full()
                    .gap(10.0)
                    .child(
                        text(format!("{}.", i + 1))
                            .font(theme::num(theme::strong()))
                            .color(k.c.text_base),
                    )
                    .child(
                        text(*t)
                            .font(theme::body())
                            .color(k.c.text_base)
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap(),
                    )
            }))
    });
    col()
        .key("result")
        .w_full()
        .pt(24.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(row().pt(2.0).child(icon(glyph, 16.0).color(ink)))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text(title)
                                .role("heading")
                                .font(theme::strong())
                                .color(k.c.text_base),
                        )
                        .child(para(k, what))
                        .children(steps)
                        .children(c.piled_up().then(|| {
                            para(
                                k,
                                l.t(
                                    "Mas há processos acumulados desde a última vez que o Windows reiniciou. Reiniciar devolve essa memória.",
                                    "But processes have piled up since Windows last restarted. Restarting gives that memory back.",
                                ),
                            )
                            .key("piled")
                        })),
                ),
        )
        .children((stuck && !c.graphics.is_empty()).then(|| {
            section(
                k,
                "graphics",
                l.t("Driver de vídeo", "Graphics driver"),
                l.t(
                    "O Faxina não sabe se existe um mais novo.",
                    "Faxina does not know whether there is a newer one.",
                )
                .into(),
                c.graphics
                    .iter()
                    .map(|g| {
                        let version = format!("{} {}", l.t("Versão", "Version"), g.version);
                        let date = g.date.as_ref().map(|d| l.day(d, &s.memory.today));
                        line(k, &g.name, version, date)
                    })
                    .collect(),
            )
        }))
        .children((!c.using.is_empty()).then(|| memory(l, k, c)))
        .child(startup(l, k, c))
        .child(details(s, k, c))
}

/// Quem usava a memória na hora do check-up, com o que dá para fazer em cada caso.
fn memory(l: Lang, k: &Kit, c: &Checkup) -> El {
    let free = c.ram.map_or(String::new(), |(total, free)| {
        let (free, total) = (l.size(free), l.size(total));
        match l {
            Lang::Pt => format!("{free} livres de {total}. "),
            Lang::En => format!("{free} free of {total}. "),
        }
    });
    let note = l.t(
        "Os que mais usavam na hora do check-up, cada um somado com o que abriu. A soma não chega ao total: faltam os programas menores e a parte dividida entre eles. Para devolver memória, feche o que você não está usando.",
        "The ones using the most when the checkup ran, each added to what it opened. They do not add up to the total: smaller programs and shared memory are left out. To give memory back, close what you are not using.",
    );
    let rows = c.using.iter().take(TOP).map(|u| {
        let (name, under) = who(l, u);
        line(k, &name, under, Some(l.size(u.bytes)))
    });
    section(
        k,
        "using",
        l.t("Quem mais usa a memória", "What uses the most memory"),
        free + note,
        rows.collect(),
    )
}

/// O nome que a pessoa reconhece e o que saber sobre ele.
fn who(l: Lang, u: &Using) -> (String, String) {
    let processes = match u.processes {
        1 => l.t("1 processo", "1 process").to_owned(),
        n => format!("{} {}", l.count(n as u64), l.t("processos", "processes")),
    };
    let known = |name: &str, what: &str| (name.to_owned(), what.to_owned());
    match u.exe.as_str() {
        "" => known(
            "Windows",
            l.t(
                "O próprio sistema. Cresce e encolhe sozinho.",
                "The system itself. It grows and shrinks on its own.",
            ),
        ),
        "vmmemWSL" => known(
            l.t("WSL, o Linux dentro do Windows", "WSL, Linux inside Windows"),
            l.t(
                "Para devolver, rode wsl --shutdown no Terminal. Salve seu trabalho antes: isso fecha tudo o que roda no Linux, também o Docker Desktop.",
                "To give it back, run wsl --shutdown in Terminal. Save your work first: that closes everything running in Linux, including Docker Desktop.",
            ),
        ),
        "vmmem" => known(
            l.t("Máquina virtual", "Virtual machine"),
            l.t(
                "A memória volta quando você a desliga no programa que a criou.",
                "The memory comes back when you turn it off in the program that created it.",
            ),
        ),
        "MsMpEng" => known(
            "Microsoft Defender",
            l.t(
                "O antivírus do Windows. Usa mais enquanto confere arquivos.",
                "The Windows antivirus. It uses more while checking files.",
            ),
        ),
        _ if u.with.is_empty() => (u.name.clone(), processes),
        _ => {
            let with = u.with[..u.with.len().min(3)].join(", ");
            (u.name.clone(), format!("{processes}, {} {with}", l.t("com", "with")))
        }
    }
}

fn startup(l: Lang, k: &Kit, c: &Checkup) -> El {
    let rows: Vec<_> = c
        .startup
        .iter()
        .map(|o| {
            let now = c
                .uses(o)
                .map(|b| format!("{} {}", l.t("usava", "was using"), l.size(b)));
            line(k, &o.name, String::new(), now)
        })
        .collect();
    let any = !rows.is_empty();
    section(
        k,
        "startup",
        l.t("O que abre com o Windows", "What opens with Windows"),
        if any {
            l.t(
                "Abrem sozinhos quando você entra e podem deixar a entrada mais lenta. Desligar um não desinstala: ele continua abrindo quando você quiser. Apps da Microsoft Store, serviços e tarefas agendadas não aparecem aqui.",
                "They open on their own when you sign in and can make it slower. Turning one off does not uninstall it: it still opens when you want. Microsoft Store apps, services and scheduled tasks are not listed here.",
            )
        } else {
            l.t(
                "Nenhum programa ligado. Apps da Microsoft Store, serviços e tarefas agendadas não aparecem aqui.",
                "No programs turned on. Microsoft Store apps, services and scheduled tasks are not listed here.",
            )
        }
        .into(),
        rows,
    )
    .child(
        row().w_full().pt(6.0).child(
            Button::new(l.t("Abrir nas Configurações", "Open in Settings"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .on_press(|_: &mut State, _: &mut Tx| {
                    if let Err(e) = startup::open_settings() {
                        eprintln!("configurações: {e}");
                    }
                })
                .build(k)
                .key("startup-settings"),
        ),
    )
}

/// Números do computador inteiro, sem cor nem julgamento: não existe um "normal" conhecido.
fn details(s: &State, k: &Kit, c: &Checkup) -> El {
    let l = s.lang;
    let m = &c.machine;
    let mut rows = vec![];
    if !m.up.is_zero() {
        rows.push(line(
            k,
            l.t("Sem reiniciar há", "Time since the last restart"),
            l.t(
                "Desligar pode não contar: com a inicialização rápida, o Windows guarda parte da memória e a traz de volta.",
                "Shutting down may not count: with fast startup, Windows saves part of the memory and brings it back.",
            )
            .into(),
            Some(lasting(l, m.up)),
        ));
    }
    if let (Some(n), Some(bytes)) = (m.kept, c.kept_bytes()) {
        rows.push(line(
            k,
            l.t(
                "Processos terminados que o Windows ainda guarda",
                "Ended processes Windows still keeps",
            ),
            format!(
                "{} {}. {}",
                l.t("Cerca de", "About"),
                l.size(bytes),
                l.t(
                    "É uma estimativa, e ter alguns é comum.",
                    "This is an estimate, and having some is common.",
                )
            ),
            Some(l.count(n)),
        ));
    }
    if let Some(bytes) = m.kernel {
        rows.push(line(
            k,
            l.t(
                "Memória do Windows e dos drivers",
                "Memory used by Windows and drivers",
            ),
            l.t(
                "O Gerenciador de Tarefas não mostra isto na lista de programas.",
                "Task Manager does not show this in the list of programs.",
            )
            .into(),
            Some(l.size(bytes)),
        ));
    }
    section(
        k,
        "details",
        l.t("Detalhes", "Details"),
        l.t(
            "Números do computador inteiro, que mudam sozinhos. Não mudam o resultado do teste.",
            "Numbers for the whole computer, which change on their own. They do not change the test result.",
        )
        .into(),
        rows,
    )
}

fn section(k: &Kit, key: &'static str, title: &'static str, note: String, rows: Vec<El>) -> El {
    col()
        .key(key)
        .w_full()
        .pt(24.0)
        .gap(6.0)
        .child(
            text(title)
                .role("heading")
                .font(theme::strong())
                .color(k.c.text_base),
        )
        .child(text(note).font(theme::small()).color(k.c.text_muted).wrap())
        .children((!rows.is_empty()).then(|| {
            col()
                .key("rows")
                .role("list")
                .label(title)
                .w_full()
                .children(
                    rows.into_iter()
                        .enumerate()
                        .map(|(i, r)| r.key(format!("r-{i}"))),
                )
        }))
}

/// "1 dia e 8 horas": as duas maiores unidades bastam.
pub fn lasting(l: Lang, d: Duration) -> String {
    let minutes = d.as_secs() / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let say = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let days_ = || say(days, l.t("dia", "day"), l.t("dias", "days"));
    let hours_ = || say(hours, l.t("hora", "hour"), l.t("horas", "hours"));
    let minutes_ = || say(minutes, l.t("minuto", "minute"), l.t("minutos", "minutes"));
    let (first, second) = match (days, hours) {
        (0, 0) => return minutes_(),
        (0, _) => (hours_(), (minutes > 0).then(minutes_)),
        _ => (days_(), (hours > 0).then(hours_)),
    };
    match second {
        Some(x) => format!("{first} {} {x}", l.t("e", "and")),
        None => first,
    }
}
