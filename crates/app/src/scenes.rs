//! Dados de mentira para ver as telas sem tocar no disco (`--scene`) e para os testes.
use crate::lang::Lang;
use crate::memory::Trouble;
use crate::state::{Flow, Preset, Run, RunStep, Screen, Show, State};
use crate::update::Latest;
use faxina_core::disk::tree::{BigFile, Folder, Mode, Tree};
use faxina_core::{
    Action, Cancel, DiskChange, Group, Item, Place, Plan, PlanLine, PlanStep, Report, Risk, Rule,
    Size, Skipped, StepResult, Text, Volume,
};
use std::path::PathBuf;
use std::sync::Arc;

const GB: u64 = 1 << 30;
type Scene = (&'static str, fn(&mut State));
pub const ALL: &[Scene] = &[
    ("limpeza", results),
    ("atualizacao", update),
    ("detalhes", |s| {
        results(s);
        s.items.retain(|i| {
            i.group == Group::Projects || i.group == Group::Containers || i.group == Group::Mobile
        });
        s.open = Some("p2".into());
    }),
    ("detalhes-emuladores", |s| {
        results(s);
        s.items.retain(|i| i.group == Group::Mobile);
        s.open = Some("avd".into());
    }),
    ("vale-olhar", |s| {
        results(s);
        s.items
            .retain(|i| i.group == Group::Unused || i.group == Group::Ai);
        s.open = Some("unused:roaming:editor-antigo".into());
    }),
    ("analisando", measuring),
    ("enchendo", |s| {
        filling(s);
        s.screen = Screen::Clean;
    }),
    ("historico-enchendo", filling),
    ("historico-enchendo-en", |s| {
        filling(s);
        s.lang = Lang::En;
    }),
    ("analisando-de-novo", |s| {
        remembered(s);
        s.screen = Screen::Clean;
        still_measuring(s);
    }),
    ("vazio", |s| {
        disks(s);
    }),
    ("compacta", |s| {
        more_on_d(s);
        s.compact = true;
        s.open = Some("p2".into());
    }),
    ("busca", |s| {
        results(s);
        s.search = rune::TextEdit::new("cache");
    }),
    ("busca-nada", |s| {
        results(s);
        s.search = rune::TextEdit::new("xyz");
    }),
    ("meta", |s| {
        results(s);
        s.checked.clear();
        s.aim(10 * GB);
    }),
    ("meta-longe", |s| {
        results(s);
        s.aim(30 * GB);
    }),
    ("tres-discos", |s| {
        more_on_d(s);
        s.toggle("p1");
    }),
    ("exibir", |s| {
        results(s);
        s.options = true;
        s.show_group(Group::Containers, false);
        s.show_group(Group::Mobile, false);
    }),
    ("grupos-ocultos", |s| {
        results(s);
        for g in Group::ALL {
            s.show_group(g, false);
        }
    }),
    ("cresceu", |s| {
        remembered(s);
        s.items
            .retain(|i| i.group == Group::Editors || i.group == Group::Ai);
        s.open = Some("biome".into());
    }),
    ("cresceu-compacta", |s| {
        remembered(s);
        s.compact = true;
        s.open = Some("biome".into());
    }),
    ("igual-a-ultima", same_as_last),
    ("igual-a-ultima-en", |s| {
        same_as_last(s);
        s.lang = Lang::En;
    }),
    ("escolhida", |s| {
        remembered(s);
        s.toggle("p1");
    }),
    ("historico", history),
    ("historico-en", |s| {
        history(s);
        s.lang = Lang::En;
    }),
    ("historico-vazio", |s| {
        results(s);
        s.screen = Screen::History;
    }),
    ("historico-ilegivel", |s| {
        results(s);
        s.screen = Screen::History;
        s.memory.trouble = Some(Trouble::Unread);
    }),
    ("contraste-historico", |s| {
        history(s);
        s.forced = Some(night_sky());
    }),
    ("checkup", |s| {
        results(s);
        s.screen = Screen::Checkup;
    }),
    ("checkup-testando", |s| {
        checkup(s, Some(0), 0);
        s.checkup = None;
        s.checking = true;
    }),
    ("checkup-certo", |s| checkup(s, Some(0), 1_564)),
    ("checkup-acumulado", |s| checkup(s, Some(0), 48_210)),
    ("checkup-problema", |s| checkup(s, Some(18), 262_144)),
    ("checkup-problema-en", |s| {
        checkup(s, Some(18), 262_144);
        s.lang = Lang::En;
    }),
    ("checkup-incerto", |s| checkup(s, Some(1), 1_580)),
    ("checkup-sem-inicio", |s| {
        checkup(s, Some(0), 1_564);
        s.lang = Lang::En;
        s.checkup.as_mut().unwrap().startup.clear();
    }),
    ("checkup-sem-teste", |s| checkup(s, None, 1_564)),
    ("checkup-limpando", |s| {
        cleaning(s);
        s.screen = Screen::Checkup;
    }),
    ("contraste-checkup", |s| {
        checkup(s, Some(18), 262_144);
        s.forced = Some(night_sky());
    }),
    ("simulacao", review),
    ("simulacao-longa", long_review),
    ("confirmar", confirm),
    ("confirmar-muitos", |s| {
        confirm(s);
        let Flow::Review(plan) = &mut s.flow else {
            return;
        };
        let lost = plan.steps.iter().find(|p| p.item.risk == Risk::Loss);
        let lost = lost.unwrap().clone();
        plan.steps.extend(vec![lost; 12]);
    }),
    ("fechar-antes", open_program),
    ("fechar-antes-de-novo", |s| {
        open_program(s);
        s.rechecked = true;
    }),
    ("fechar-antes-en", |s| {
        open_program(s);
        s.rechecked = true;
        s.lang = Lang::En;
    }),
    ("docker", docker),
    ("docker-disco", |s| {
        docker(s);
        s.items.retain(|i| i.group == Group::Containers);
        s.open = Some("docker-disk".into());
    }),
    ("docker-simulacao", docker_review),
    ("docker-confirmar", |s| {
        docker_review(s);
        s.confirm = true;
    }),
    ("docker-relatorio", docker_done),
    ("docker-relatorio-en", |s| {
        docker_done(s);
        s.lang = Lang::En;
    }),
    ("limpando", cleaning),
    ("relatorio", done),
    ("relatorio-sem-registro", |s| {
        done(s);
        s.record = crate::record::Status::Missing;
    }),
    ("relatorio-incompleto", |s| {
        done(s);
        s.record = crate::record::Status::Partial(r"C:\registros\limpeza.txt".into());
    }),
    ("simulacao-dois-discos", |s| {
        review(s);
        on_two_disks(s);
        s.left_out = 2;
        s.flow = Flow::Review(plan(s));
    }),
    ("limpando-dois-discos", two_disks),
    ("relatorio-dois-discos", |s| {
        done(s);
        let Flow::Done(r, snapshot) = &mut s.flow else {
            return;
        };
        r.disks.push(DiskChange {
            letter: 'D',
            before: 334 * GB,
            after: 338 * GB,
        });
        s.volumes[1].free += 4 * GB;
        snapshot[1].free = s.volumes[1].free;
    }),
    ("relatorio-parado", |s| {
        done(s);
        let Flow::Done(r, _) = &mut s.flow else {
            return;
        };
        r.steps.truncate(2);
        r.cancelled = true;
    }),
    ("explorar", explore_start),
    ("varrendo", scanning),
    ("pastas", tree),
    ("pastas-sem-permissao", missing),
    ("pastas-sem-permissao-en", |s| {
        missing(s);
        s.lang = Lang::En;
    }),
    ("pastas-com-permissao", |s| {
        missing(s);
        let t = Arc::make_mut(s.explore.tree.as_mut().unwrap());
        (t.mode, t.unread) = (Mode::Mft, 3);
    }),
    ("pastas-limpaveis", |s| painted(s, 7, Show::Folders)),
    ("mapa", |s| painted(s, 7, Show::Map)),
    ("mapa-en", |s| {
        painted(s, 7, Show::Map);
        s.lang = Lang::En;
    }),
    ("mapa-pasta", |s| painted(s, 9, Show::Map)),
    ("mapa-raiz", |s| painted(s, 0, Show::Map)),
    ("mapa-inteira", |s| painted(s, 12, Show::Map)),
    ("mapa-muitas", |s| many_folders(s, 300)),
    ("mapa-antigo", |s| {
        painted(s, 0, Show::Map);
        s.explore.old = true;
        s.paint();
    }),
    ("arquivos", |s| {
        tree(s);
        s.show = Show::Files;
    }),
    ("arquivos-filtro", |s| {
        tree(s);
        s.show = Show::Files;
        s.explore.find = rune::TextEdit::new("hiber");
    }),
    ("arquivos-soltos", |s| {
        tree(s);
        s.show = Show::Files;
        s.explore.find = rune::TextEdit::new(r"C:\");
        s.explore.loose = Some(r"C:\".into());
    }),
    ("arquivos-nenhum", |s| {
        tree(s);
        s.show = Show::Files;
        s.explore.find = rune::TextEdit::new("xyz");
    }),
    ("contraste", |s| {
        results(s);
        s.forced = Some(night_sky());
    }),
    ("contraste-pastas", |s| {
        tree(s);
        s.forced = Some(night_sky());
    }),
    ("contraste-mapa", |s| {
        painted(s, 9, Show::Map);
        s.forced = Some(night_sky());
    }),
    ("contraste-relatorio", |s| {
        done(s);
        s.forced = Some(night_sky());
    }),
    ("contraste-confirmar", |s| {
        confirm(s);
        s.forced = Some(night_sky());
    }),
    ("contraste-ajustes", |s| {
        settings(s);
        s.forced = Some(night_sky());
    }),
    ("acoes", |s| act(s, "")),
    ("acoes-busca", |s| act(s, "projeto")),
    ("acoes-nada", |s| act(s, "apagar")),
    ("acoes-en", |s| {
        s.lang = Lang::En;
        act(s, "s");
    }),
    ("acoes-explorar", |s| {
        tree(s);
        s.palette = Some(crate::ui::Palette::open(s, ""));
    }),
    ("contraste-acoes", |s| {
        act(s, "");
        s.forced = Some(night_sky());
    }),
    ("mudar-cache", |s| moving(s, "npm")),
    ("mudar-cache-en", |s| {
        moving(s, "pip");
        s.lang = Lang::En;
    }),
    ("mudar-cache-volta-linha", moving_back),
    ("mudar-cache-volta", |s| {
        moving_back(s);
        let of = crate::ui::movable(s)[0];
        crate::ui::Guide::open(s, of);
    }),
    ("mudar-cache-linha", |s| {
        moving(s, "npm");
        s.moving = None;
        s.items.retain(|i| i.group == Group::Packages);
        s.open = Some("npm".into());
    }),
    ("ajustes", settings),
    ("ajustes-atualizacao", |s| {
        update(s);
        settings(s);
    }),
    ("ajustes-atualizacao-en", |s| {
        update(s);
        settings(s);
        s.lang = Lang::En;
    }),
    ("ajustes-sem-resposta", |s| {
        settings(s);
        s.latest = Latest::Failed;
    }),
    ("ajustes-protegidas", |s| {
        settings(s);
        s.protected = vec![
            r"C:\Users\ana\clientes\contrato-2026".into(),
            r"D:\backup".into(),
        ];
        s.lost = vec![r"D:\backup".into()];
    }),
    ("ajustes-prazos", limits),
    ("ajustes-prazos-en", |s| {
        limits(s);
        s.lang = Lang::En;
    }),
    ("ajustes-regras", rules),
    ("ajustes-regras-erro", |s| {
        rules(s);
        s.draft.folder = rune::TextEdit::new("obj");
        s.draft.beside = rune::TextEdit::new("src/*");
        s.draft.tried = true;
        s.unsaved_rules = true;
    }),
    ("ajustes-regras-en", |s| {
        rules(s);
        s.draft.folder = rune::TextEdit::new("a/b");
        s.draft.tried = true;
        s.lang = Lang::En;
    }),
    ("regra-na-lista", |s| {
        results(s);
        s.items.retain(|i| i.group == Group::Projects);
        let it = ruled("loja", 4.0);
        s.open = Some(it.id.clone());
        s.items.insert(0, it);
    }),
    ("sem-projetos", without_projects),
    ("sem-projetos-en", |s| {
        without_projects(s);
        s.lang = Lang::En;
    }),
    ("ajustes-sem-projetos", |s| {
        without_projects(s);
        s.screen = Screen::Settings;
    }),
    ("ajustes-perdidos", |s| {
        s.lost_settings = true;
        results(s);
    }),
    ("ajustes-presos", unread),
    ("ajustes-presos-en", |s| {
        unread(s);
        s.lang = Lang::En;
    }),
    ("ajustes-presos-listas", |s| {
        unread(s);
        limits(s);
        (s.unsaved, s.unsaved_limits) = (true, true);
    }),
    ("ajustes-na-limpeza", |s| {
        cleaning(s);
        limits(s);
    }),
    ("prazo-na-linha", |s| {
        results(s);
        s.items.retain(|i| i.idle_days.is_some());
        s.items.iter_mut().for_each(|i| i.idle_limit = Some(15));
    }),
    ("limpeza-en", |s| {
        results(s);
        s.lang = Lang::En;
    }),
    ("meta-en", |s| {
        results(s);
        s.lang = Lang::En;
        s.aim(30 * GB);
    }),
    ("ajustes-en", |s| {
        settings(s);
        s.lang = Lang::En;
    }),
];

fn disks(s: &mut State) {
    s.detected = vec![
        r"C:\Users\ana\projetos".into(),
        r"C:\Users\ana\trabalho\clientes".into(),
    ];
    s.volumes = vec![
        Volume {
            letter: 'C',
            label: String::new(),
            total: 475 * GB,
            free: 27 * GB + GB / 2,
            ntfs: true,
        },
        Volume {
            letter: 'D',
            label: "Novo volume".into(),
            total: 465 * GB,
            free: 334 * GB,
            ntfs: true,
        },
    ];
}
fn item(
    id: &str,
    group: Group,
    risk: Risk,
    name: Text,
    consequence: Text,
    size: Size,
    action: Action,
) -> Item {
    let places = match &action {
        Action::Delete { paths } => paths.iter().map(|p| place(p, size.bytes())).collect(),
        _ => vec![],
    };
    Item {
        id: id.into(),
        name,
        group,
        risk,
        consequence,
        note: None,
        action,
        places,
        size,
        logical: size.bytes(),
        unread: false,
        close_first: vec![],
        blocked: None,
        preselect: risk == Risk::Safe,
        idle_days: None,
        idle_limit: None,
        by_hand: false,
        disk: (group != Group::Containers).then_some('C'),
    }
}
fn place(path: &std::path::Path, bytes: u64) -> Place {
    Place {
        path: path.into(),
        bytes,
        whole: true,
    }
}
fn del(p: &str) -> Action {
    Action::Delete {
        paths: vec![PathBuf::from(format!(r"C:\Users\ana\{p}"))],
    }
}
fn gb(x: f64) -> u64 {
    (x * GB as f64) as u64
}

pub fn update(s: &mut State) {
    results(s);
    s.latest = crate::update::compare(
        env!("CARGO_PKG_VERSION"),
        br#"{"tag_name":"v99.0.0","draft":false,"prerelease":false}"#,
    );
}

pub fn results(s: &mut State) {
    disks(s);
    let again = Text::new(
        "A próxima instalação baixa os pacotes de novo e precisa de internet.",
        "The next install downloads packages again and needs internet.",
    );
    let deps = Text::new(
        "Para voltar ao projeto, será preciso instalar as dependências de novo.",
        "You must reinstall dependencies to work on it again.",
    );
    let mut items = vec![
        item(
            "temp",
            Group::System,
            Risk::Safe,
            Text::new("Arquivos temporários", "Temporary files"),
            Text::new(
                "Arquivos temporários com mais de um dia. Você não perde nada.",
                "Temporary files over a day old. You lose nothing.",
            ),
            Size::Exact(gb(2.3)),
            del(r"AppData\Local\Temp"),
        ),
        item(
            "lixeira",
            Group::System,
            Risk::Loss,
            Text::new("Lixeira", "Recycle Bin"),
            Text::new(
                "Os arquivos da Lixeira não poderão ser recuperados.",
                "Files in the Recycle Bin can't be recovered.",
            ),
            Size::Exact(gb(0.3)),
            Action::RecycleBin { drive: 'C' },
        ),
        item(
            "pnpm",
            Group::Packages,
            Risk::Safe,
            Text::same("pnpm"),
            Text::new(
                "Remove só pacotes que nenhum projeto usa.",
                "Removes only packages no project uses.",
            ),
            Size::UpTo(gb(4.1)),
            Action::Command {
                exe: r"C:\Users\ana\pnpm.cmd".into(),
                args: vec!["store".into(), "prune".into()],
            },
        ),
        item(
            "npm",
            Group::Packages,
            Risk::Safe,
            Text::same("npm"),
            again.clone(),
            Size::Exact(gb(1.6)),
            Action::Command {
                exe: r"C:\nodejs\npm.cmd".into(),
                args: ["cache", "clean", "--force"].map(String::from).to_vec(),
            },
        ),
        item(
            "uv",
            Group::Packages,
            Risk::Safe,
            Text::same("uv"),
            again,
            Size::UpTo(gb(4.5)),
            Action::Command {
                exe: r"C:\uv.exe".into(),
                args: ["cache", "prune"].map(String::from).to_vec(),
            },
        ),
        item(
            "p1",
            Group::Projects,
            Risk::Rebuild,
            Text::same(r"api-pagamentos\target"),
            Text::new(
                "A próxima compilação será completa e pode levar vários minutos.",
                "The next build starts from zero and may take minutes.",
            ),
            Size::Exact(gb(4.0)),
            del(r"projetos\api-pagamentos\target"),
        ),
        item(
            "p2",
            Group::Projects,
            Risk::Rebuild,
            Text::same(r"loja\node_modules"),
            deps,
            Size::Exact(gb(0.2)),
            del(r"projetos\loja\node_modules"),
        ),
        item(
            "biome",
            Group::Editors,
            Risk::Safe,
            Text::new("Cópias repetidas do Biome", "Repeated Biome copies"),
            Text::new(
                "Cópias repetidas de um formatador de código. O editor baixa de novo se precisar.",
                "Repeated copies of a code formatter. The editor restores one if needed.",
            ),
            Size::Exact(gb(8.4)),
            del(r"AppData\Roaming\Code\User\workspaceStorage"),
        ),
        item(
            "edge",
            Group::Browsers,
            Risk::Safe,
            Text::new("Cache do Edge", "Edge cache"),
            Text::new(
                "Sites abrem mais devagar na primeira visita. Senhas e logins ficam.",
                "Sites load slower once. Passwords and logins stay.",
            ),
            Size::Exact(gb(5.5)),
            del(r"AppData\Local\Microsoft\Edge"),
        ),
        item(
            "docker",
            Group::Containers,
            Risk::Rebuild,
            Text::same("Docker"),
            Text::new(
                "Remove contêineres parados e cache de build. Seus volumes de dados ficam.",
                "Removes stopped containers and build cache. Data volumes stay.",
            ),
            Size::Unknown,
            Action::Command {
                exe: "docker.exe".into(),
                args: ["system", "prune", "--force"].map(String::from).to_vec(),
            },
        ),
        item(
            "claude",
            Group::Ai,
            Risk::Loss,
            Text::new("Conversas antigas do Claude Code", "Old Claude Code chats"),
            Text::new(
                "Conversas com mais de 14 dias não poderão ser retomadas. A memória dos projetos fica.",
                "Chats over 14 days old can't be resumed. Project memory stays.",
            ),
            Size::Exact(gb(3.2)),
            del(r".claude\projects"),
        ),
        item(
            "avd",
            Group::Mobile,
            Risk::Loss,
            Text::new("Emuladores do Android", "Android emulators"),
            Text::new(
                "O Faxina não apaga emuladores.",
                "Faxina does not delete emulators.",
            ),
            Size::Exact(gb(6.5)),
            Action::Guide(Text::new(
                "Abra o Android Studio, vá em Device Manager e apague os que não usa.",
                "Open Android Studio, go to Device Manager and delete the ones you don't use.",
            )),
        ),
        item(
            "unused:roaming:editor-antigo",
            Group::Unused,
            Risk::Loss,
            Text::same("Editor Antigo"),
            Text::new(
                "Pode guardar jogos salvos, projetos ou ajustes. Confira antes de apagar.",
                "It may hold saved games, projects or settings. Check before deleting.",
            ),
            Size::Exact(gb(1.9)),
            Action::Guide(Text::new(
                "Nenhum arquivo daqui muda há muito tempo, mas o programa ainda pode estar em uso. O Faxina não apaga esta pasta, porque não sabe o que há nela. Se você não usa mais o programa, desinstale-o em Configurações > Aplicativos. Se já desinstalou, abra a pasta e veja o que ficou.",
                "No file here has changed in a long time, but the program may still be in use. Faxina does not delete this folder, because it can't tell what is in it. If you no longer use the program, uninstall it in Settings > Apps. If you already did, open the folder and see what was left.",
            )),
        ),
    ];
    items[12].idle_days = Some(305);
    items[12].places = vec![place(
        std::path::Path::new(r"C:\Users\ana\AppData\Roaming\Editor Antigo"),
        gb(1.9),
    )];
    items[11].places = [("Tablet", 2.4), ("Pixel_9", 4.1)]
        .map(|(name, size)| {
            let at = format!(r"C:\Users\ana\.android\avd\{name}.avd");
            place(std::path::Path::new(&at), gb(size))
        })
        .into();
    items[5].idle_days = Some(35);
    items[6].idle_days = Some(107);
    items[6].logical = gb(1.1);
    items[6].note = Some(Text::new(
        "A maior parte só volta depois do pnpm store prune, que roda em seguida.",
        "Most of it returns only after pnpm store prune, which runs next.",
    ));
    items[8].close_first = vec!["Microsoft Edge".into()];
    items[8].preselect = false;
    items[9].blocked = Some(Text::new(
        "O Docker está fechado. Abra o Docker Desktop e analise de novo.",
        "Docker is closed. Open Docker Desktop and analyze again.",
    ));
    for i in items {
        s.on_analyze(faxina_core::AnalyzeEvent::Item(Box::new(i)));
    }
    s.on_analyzed(true);
}
/// Três meses de uso: análises e limpezas em dias diferentes.
pub fn remembered(s: &mut State) {
    results(s);
    let now = s.items.clone();
    for (day, part) in [
        ("2026-10-09", 0.6),
        ("2026-11-14", 0.8),
        ("2026-12-12", 0.5),
    ] {
        s.memory.today = day.into();
        s.memory.confirmed(
            ["temp", "uv", "npm", "edge", "biome", "claude", "velho"]
                .map(String::from)
                .into(),
        );
        let steps = now
            .iter()
            .filter(|i| ["temp", "uv", "npm", "edge"].contains(&&*i.id));
        let steps = steps.map(|i| StepResult {
            id: i.id.clone(),
            name: i.name.clone(),
            freed: (i.size.bytes() as f64 * part) as u64,
            ..Default::default()
        });
        let report = Report {
            steps: steps.collect(),
            ..Default::default()
        };
        s.memory.cleaned(&now, &report);
    }
    let mut then = now.clone();
    for i in &mut then {
        if let Size::Exact(b) = &mut i.size {
            *b = match &*i.id {
                "biome" => *b - gb(2.3),
                "claude" => *b + gb(0.4),
                _ => *b,
            };
        }
    }
    s.memory.today = "2026-12-14".into();
    s.memory.saw(&then);
    s.memory.today = "2026-12-26".into();
}
fn same_as_last(s: &mut State) {
    remembered(s);
    s.choose(Preset::Last);
}
fn unread(s: &mut State) {
    (s.lost_settings, s.unread_settings) = (true, true);
    results(s);
    s.toggle("temp");
}
fn moving(s: &mut State, id: &str) {
    results(s);
    let mut pip = s.items.iter().find(|i| i.id == "npm").unwrap().clone();
    pip.id = "pip".into();
    pip.name = Text::new("Cache do pip", "pip cache");
    s.items.push(pip);
    let all = crate::ui::movable(s).into_iter();
    let of = all.zip(["npm", "pip"]).find(|m| m.1 == id);
    s.moving = of.map(|(of, id)| crate::ui::Guide {
        of,
        folder: format!(r"D:\{id}-cache"),
        account: "S-1-5-21-1004336348-1177238915-682003330-1001".into(),
        copied: false,
    });
}
fn moving_back(s: &mut State) {
    moving(s, "npm");
    s.moving = None;
    s.placed = vec![("npm", r"D:\npm-cache".into())];
    s.items.retain(|i| i.group == Group::Packages);
    s.items.iter_mut().find(|i| i.id == "npm").unwrap().disk = Some('D');
    s.open = Some("npm".into());
}
/// Nenhuma pasta de projetos neste computador.
pub fn without_projects(s: &mut State) {
    results(s);
    s.items.retain(|i| i.group != Group::Projects);
    s.detected.clear();
}
/// O que a regra "obj ao lado de *.csproj" achou em um projeto.
fn ruled(project: &str, size: f64) -> Item {
    let mut it = item(
        &format!(r"rule/obj/*.csproj:C:\Users\ana\projetos\{project}"),
        Group::Projects,
        Risk::Loss,
        Text {
            pt: format!("{project} · obj (sua regra)").into(),
            en: format!("{project} · obj (your rule)").into(),
        },
        Text::new(
            "Uma regra sua achou esta pasta. O git não guarda cópia dela e o Faxina não sabe como refazer.",
            "One of your rules found this folder. Git keeps no copy of it and Faxina does not know how to rebuild it.",
        ),
        Size::Exact(gb(size)),
        del(&format!(r"projetos\{project}\src\obj")),
    );
    (it.by_hand, it.idle_days) = (true, Some(107));
    it
}
pub fn rules(s: &mut State) {
    results(s);
    s.items
        .extend([ruled("loja", 0.9), ruled("api-pagamentos", 0.3)]);
    settings(s);
    let rule = |folder: &str, beside: &str, days| Rule {
        folder: folder.into(),
        beside: beside.into(),
        days,
    };
    s.rules = vec![
        rule("obj", "*.csproj", 90),
        rule("Pods", "Podfile.lock", 60),
    ];
}
fn limits(s: &mut State) {
    settings(s);
    s.limits = vec![
        (r"C:\Users\ana\projetos\testes".into(), 15),
        (r"C:\Users\ana\clientes".into(), 90),
        (r"D:\arquivo\contratos".into(), 60),
    ];
    s.lost = vec![r"C:\Users\ana\clientes".into()];
    s.stray = vec![r"D:\arquivo\contratos".into()];
}
fn checkup(s: &mut State, stuck: Option<usize>, kept: u64) {
    use faxina_core::disk::checkup::{Graphics, Machine};
    use faxina_core::disk::{memory::Using, startup::Opens};
    let using = |name: &str, exe: &str, mb: u64, processes, with: &[&str]| Using {
        name: name.into(),
        exe: exe.into(),
        bytes: mb << 20,
        processes,
        with: with.iter().map(|&w| w.into()).collect(),
    };
    let opens = |name: &str, exe: &str| Opens {
        name: name.into(),
        exe: exe.into(),
    };
    results(s);
    s.screen = Screen::Checkup;
    let card = |name: &str, version: &str, date: &str| Graphics {
        name: name.into(),
        version: version.into(),
        date: Some(date.into()),
    };
    s.checkup = Some(faxina_core::checkup::Checkup {
        stuck,
        machine: Machine {
            kept: Some(kept),
            kernel: Some((3 << 30) + kept * (64 << 10)),
            up: std::time::Duration::from_secs(32 * 3600),
        },
        graphics: vec![
            card(
                "Placa integrada Exemplo 780",
                "32.0.12011.1036",
                "2025-08-12",
            ),
            card("Placa dedicada Exemplo 4060", "31.0.15.5222", "2026-04-03"),
        ],
        ram: Some((16 * GB, 5 * GB)),
        using: vec![
            using("vmmemWSL", "vmmemWSL", 4_300, 1, &[]),
            using(
                "Editor Exemplo",
                "editor",
                2_150,
                47,
                &["node", "git", "terminal", "python"],
            ),
            using("", "", 1_480, 163, &["dwm", "explorer"]),
            using("Navegador Exemplo", "navegador", 1_240, 22, &[]),
            using("MsMpEng", "MsMpEng", 410, 1, &[]),
            using(
                "Conversas Exemplo",
                "conversas",
                380,
                6,
                &["conversas-chamada"],
            ),
            using("Música Exemplo", "musica", 190, 4, &[]),
        ],
        startup: vec![
            opens("Conversas Exemplo", "conversas"),
            opens("Música Exemplo", "musica"),
            opens(
                "Atualizador de um programa com nome bem comprido, de uma empresa também comprida",
                "atualizador",
            ),
            opens("Painel de som Exemplo", "som"),
        ],
    });
}
fn filling(s: &mut State) {
    history(s);
    let (today, now) = (s.memory.today.clone(), s.volumes.clone());
    for (day, more) in [("11-28", 21), ("12-04", 17), ("12-10", 12), ("12-17", 6)] {
        s.memory.today = format!("2026-{day}");
        let mut then = now.clone();
        then[0].free += more * GB;
        s.memory.measured(&then);
    }
    s.memory.today = today;
    s.memory.measured(&now);
}
pub fn history(s: &mut State) {
    remembered(s);
    s.screen = Screen::History;
}
fn measuring(s: &mut State) {
    results(s);
    still_measuring(s);
}
fn still_measuring(s: &mut State) {
    for i in s
        .items
        .iter_mut()
        .filter(|i| ["npm", "uv", "edge", "p2"].contains(&&*i.id))
    {
        i.size = Size::Measuring;
    }
    s.analyzing = Some(Cancel::default());
    s.progress = (18, 31);
}
fn plan(s: &State) -> Plan {
    let steps: Vec<_> = s
        .chosen()
        .map(|i| PlanStep {
            gain: match i.group {
                Group::Containers => 0,
                _ if !i.close_first.is_empty() => 0,
                _ => i.size.bytes(),
            },
            lines: match &i.action {
                Action::Delete { paths } => paths
                    .iter()
                    .map(|p| PlanLine {
                        what: p.display().to_string(),
                        bytes: Some(i.size.bytes()),
                    })
                    .collect(),
                Action::Command { exe, args } => vec![PlanLine {
                    what: format!("{} {}", exe.display(), args.join(" ")),
                    bytes: None,
                }],
                _ => vec![],
            },
            waits: i.id == "biome" || !i.close_first.is_empty(),
            warning: match &*i.id {
                "edge" => Some(Text::new(
                    "Feche antes: Microsoft Edge. Com isso aberto, este passo não será feito.",
                    "Close first: Microsoft Edge. While it is open, this step is skipped.",
                )),
                "biome" => Some(Text::new(
                    "O VS Code está aberto. Arquivos em uso serão pulados.",
                    "VS Code is open. Files in use will be skipped.",
                )),
                "docker-prune" => i.note.clone(),
                _ => None,
            },
            item: i.clone(),
        })
        .collect();
    Plan {
        estimate: steps.iter().map(|p| p.gain).sum(),
        steps,
    }
}
pub fn review(s: &mut State) {
    results(s);
    s.toggle("p1");
    s.toggle("claude");
    s.flow = Flow::Review(plan(s));
}
/// Só o cache de um navegador aberto: nada roda até fechar.
pub fn open_program(s: &mut State) {
    results(s);
    s.checked.clear();
    s.toggle("edge");
    s.simulate();
    s.flow = Flow::Review(plan(s));
}
/// Dois itens com mais caminhos do que cabem de uma vez.
pub fn long_review(s: &mut State) {
    review(s);
    let Flow::Review(p) = &mut s.flow else { return };
    p.steps.truncate(2);
    for step in &mut p.steps {
        step.lines = (0..250)
            .map(|n| PlanLine {
                what: format!(r"C:\Temp\item-{n}"),
                bytes: Some(n << 20),
            })
            .collect();
    }
}
fn confirm(s: &mut State) {
    review(s);
    s.confirm = true;
}
fn result(p: &PlanStep) -> StepResult {
    StepResult {
        id: p.item.id.clone(),
        name: p.item.name.clone(),
        freed: p.item.size.bytes(),
        removed: 1200,
        ..Default::default()
    }
}
/// O Docker aberto, com espaço para soltar, e só ele marcado.
pub fn docker(s: &mut State) {
    results(s);
    let i = s.items.iter_mut().find(|i| i.id == "docker").unwrap();
    i.id = "docker-prune".into();
    i.name = Text::new(
        "Docker: contêineres parados e sobras de compilação",
        "Docker: stopped containers and build leftovers",
    );
    (i.blocked, i.risk) = (None, Risk::Loss);
    (i.size, i.logical) = (Size::UpTo(gb(14.1)), gb(14.1));
    i.note = Some(Text::new(
        "O espaço volta para o Docker, não direto para o Windows.",
        "Space returns to Docker, not directly to Windows.",
    ));
    let mut disk = i.clone();
    disk.id = "docker-disk".into();
    disk.name = Text::new("Disco virtual do Docker", "Docker virtual disk");
    disk.consequence = Text::new(
        "Nada se perde: compactar só devolve ao Windows o espaço já livre dentro do Docker.",
        "Nothing is lost: compacting only returns to Windows the space already free inside Docker.",
    );
    disk.action = Action::Guide(Text::new(
        "Limpe o Docker, feche o Docker Desktop e rode no Terminal como administrador:\nwsl --shutdown\ndiskpart",
        "Clean Docker, quit Docker Desktop and run in Terminal as administrator:\nwsl --shutdown\ndiskpart",
    ));
    (disk.size, disk.logical, disk.note) = (Size::Unknown, gb(26.7), None);
    s.on_analyze(faxina_core::AnalyzeEvent::Item(Box::new(disk)));
    s.on_analyzed(true);
    s.checked.clear();
    s.toggle("docker-prune");
}
pub fn docker_review(s: &mut State) {
    docker(s);
    s.flow = Flow::Review(plan(s));
}
pub fn docker_done(s: &mut State) {
    docker_review(s);
    let plan = plan(s);
    let mut step = result(&plan.steps[0]);
    (step.freed, step.removed, step.inside) = (0, 0, Some(gb(9.2)));
    s.asked = plan.steps.into_iter().map(|p| p.item).collect();
    s.record = crate::record::Status::Complete(r"C:\registros\limpeza.txt".into());
    let free = s.volumes[0].free;
    let report = Report {
        disks: vec![DiskChange {
            letter: 'C',
            before: free,
            after: free,
        }],
        steps: vec![step],
        cancelled: false,
    };
    s.flow = Flow::Done(report, s.volumes.clone());
}
/// O projeto mora em D:, o resto em C:.
fn on_two_disks(s: &mut State) {
    let project = s.items.iter_mut().find(|i| i.id == "p1");
    project.unwrap().disk = Some('D');
}
/// Uma lista mais cheia, com itens em três discos.
pub fn more_on_d(s: &mut State) {
    results(s);
    on_two_disks(s);
    s.volumes.push(Volume {
        letter: 'E',
        ..s.volumes[1].clone()
    });
    let mut other = s.items.iter().find(|i| i.id == "p2").unwrap().clone();
    other.id = r"venv:E:\estudos\previsao".into();
    other.name = Text::new(
        "previsao · ambiente Python",
        "previsao · Python environment",
    );
    (other.disk, other.note, other.size) = (Some('E'), None, Size::Exact(gb(1.4)));
    s.on_analyze(faxina_core::AnalyzeEvent::Item(Box::new(other)));
    s.on_analyzed(true);
}
pub fn two_disks(s: &mut State) {
    review(s);
    on_two_disks(s);
    run(s);
}
fn act(s: &mut State, find: &str) {
    results(s);
    s.palette = Some(crate::ui::Palette::open(s, find));
}
pub fn cleaning(s: &mut State) {
    review(s);
    run(s);
}
fn run(s: &mut State) {
    let p = plan(s);
    let results: Vec<_> = p
        .steps
        .iter()
        .enumerate()
        .map(|(i, x)| (i < 3).then(|| result(x)))
        .collect();
    s.flow = Flow::Cleaning(Run {
        steps: p
            .steps
            .iter()
            .map(|x| RunStep {
                name: x.item.name.clone(),
                bytes: x.item.size.bytes(),
                gain: x.gain,
                disk: x.item.disk,
            })
            .collect(),
        freed: results.iter().flatten().map(|r| r.freed).sum(),
        results,
        current: 3,
        current_freed: gb(1.2),
        stopping: false,
        checking: false,
    });
}
pub fn done(s: &mut State) {
    review(s);
    s.asked = plan(s).steps.into_iter().map(|p| p.item).collect();
    s.record = crate::record::Status::Complete(r"C:\registros\limpeza.txt".into());
    let mut steps: Vec<_> = plan(s).steps.iter().map(result).collect();
    steps[0].skipped_total = 12;
    steps[0].skipped = vec![Skipped {
        path: r"C:\Users\ana\AppData\Local\Temp\bun-1234\chroma.exe".into(),
        reason: Text::new("Arquivo em uso.", "File in use."),
        held_by: vec!["bun.exe (8124) ← claude.exe (4410)".into()],
    }];
    steps[1].error = Some(Text::new(
        "O uv está em uso por outro programa. Feche o terminal e tente de novo.",
        "uv is in use by another program. Close the terminal and try again.",
    ));
    steps[1].freed = 0;
    let before = s.volumes[0].free;
    s.volumes[0].free += steps.iter().map(|x| x.freed).sum::<u64>();
    let report = Report {
        disks: vec![DiskChange {
            letter: 'C',
            before,
            after: s.volumes[0].free,
        }],
        steps,
        cancelled: false,
    };
    s.rest = Some(s.left(&report));
    s.flow = Flow::Done(report, s.volumes.clone());
}
/// Um dos temas de contraste que vêm no Windows 11.
fn night_sky() -> rune::SystemContrast {
    let c = |s| rune::hex(s).unwrap();
    rune::SystemContrast {
        window: c("#000000"),
        text: c("#ffffff"),
        highlight: c("#d6b4fd"),
        highlight_text: c("#2b2b2b"),
        disabled: c("#a6a6a6"),
        button: c("#000000"),
        button_text: c("#ffee32"),
        link: c("#8080ff"),
    }
}
fn explore_start(s: &mut State) {
    disks(s);
    s.screen = Screen::Explore;
}
pub fn scanning(s: &mut State) {
    explore_start(s);
    s.explore.scanning = Some(Cancel::default());
    s.explore.seen = (1_284_530, 212 * GB);
}
pub fn tree(s: &mut State) {
    explore_start(s);
    let f = |parent, name: &str, p: f64, l: f64, children: Vec<u32>| Folder {
        parent,
        name: name.into(),
        physical: gb(p),
        logical: gb(l),
        files: 1000,
        children,
    };
    let folders = vec![
        f(None, "", 447.5, 512.0, vec![1, 3, 2, 4]),
        f(Some(0), "Users", 284.0, 343.0, vec![5, 6]),
        f(Some(0), "Windows", 38.2, 44.0, vec![]),
        f(Some(0), "Program Files", 61.0, 61.0, vec![]),
        f(Some(0), "ProgramData", 21.0, 21.0, vec![]),
        f(Some(1), "ana", 281.0, 340.0, vec![7, 8]),
        f(Some(1), "Public", 0.1, 0.1, vec![]),
        f(Some(5), "AppData", 146.0, 160.0, vec![9, 10, 11]),
        f(Some(5), "projetos", 92.0, 130.0, vec![15]),
        f(Some(7), "Local", 104.0, 116.0, vec![13, 12, 14]),
        f(Some(7), "Roaming", 38.0, 38.0, vec![]),
        f(Some(7), "LocalLow", 1.2, 1.2, vec![]),
        f(Some(9), "Temp", 12.4, 12.4, vec![16]),
        f(Some(9), "Docker", 68.0, 72.0, vec![]),
        f(Some(9), "Microsoft", 9.6, 9.6, vec![]),
        f(Some(8), "api-pagamentos", 12.0, 12.0, vec![]),
        f(Some(12), "npm-cache", 12.4, 12.4, vec![]),
    ];
    let big = vec![
        BigFile {
            folder: 7,
            name: "docker_data.vhdx".into(),
            physical: gb(24.2),
            logical: gb(24.2),
        },
        BigFile {
            folder: 0,
            name: "hiberfil.sys".into(),
            physical: gb(6.7),
            logical: gb(6.7),
        },
    ];
    s.explore.tree = Some(Arc::new(Tree {
        root: r"C:\".into(),
        folders,
        big,
        unread: 214,
        mode: Mode::Walk,
    }));
    s.explore.at = 1;
}
/// A varredura comum deixou 20 GB de fora.
pub fn missing(s: &mut State) {
    tree(s);
    s.explore.used = gb(467.5);
}
/// Uma pasta aberta com a lista da Limpeza já pronta.
fn painted(s: &mut State, at: u32, show: Show) {
    results(s);
    tree(s);
    (s.explore.at, s.show) = (at, show);
    s.paint();
}
/// Uma pasta com mais subpastas do que cabem no mapa.
pub fn many_folders(s: &mut State, n: u32) {
    tree(s);
    s.show = Show::Map;
    let t = Arc::make_mut(s.explore.tree.as_mut().unwrap());
    let from = t.folders.len() as u32;
    t.folders[2].children = (from..from + n).collect();
    for i in 0..n {
        let bytes = 38 * GB / u64::from(n + i * i / 8);
        t.folders.push(Folder {
            parent: Some(2),
            name: format!("servico-{i}").into(),
            physical: bytes,
            logical: bytes,
            files: 10,
            children: vec![],
        });
    }
    s.explore.at = 2;
}
pub fn settings(s: &mut State) {
    disks(s);
    if s.latest == Latest::Unasked {
        s.latest = Latest::Installed;
    }
    s.screen = Screen::Settings;
}
