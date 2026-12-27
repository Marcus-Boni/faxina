//! Guia para levar o cache do npm ou do pip a outro disco, e trazer de volta. O Faxina só ensina: quem muda é a pessoa.
use crate::lang::Lang;
use crate::state::State;
use crate::theme;
use rune::{El, LiveRegion, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit};
use std::path::{Path, PathBuf};

/// Qual cache, e para onde.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Move {
    tool: &'static str,
    to: char,
    /// De volta à pasta de costume.
    back: bool,
}

/// O guia aberto, com o que o comando precisa.
#[derive(Clone, PartialEq, Debug)]
pub struct Guide {
    pub of: Move,
    /// A pasta nova; na volta, a que fica para trás.
    pub folder: String,
    /// O SID da conta, única dona da pasta nova.
    pub account: String,
    pub copied: bool,
}

fn var(tool: &str) -> &'static str {
    match tool {
        "npm" => "NPM_CONFIG_CACHE",
        _ => "PIP_CACHE_DIR",
    }
}

/// Os caches que uma variável já manda para outra pasta.
pub fn placed() -> Vec<(&'static str, PathBuf)> {
    let set = |tool| Some((tool, PathBuf::from(std::env::var_os(var(tool))?)));
    let all = ["npm", "pip"].into_iter().filter_map(set);
    all.filter(|(_, p)| !p.as_os_str().is_empty()).collect()
}

impl Guide {
    pub fn open(s: &mut State, of: Move) {
        // Reaberto na mesma sessão, ensina a mesma pasta: se o comando já rodou, um nome novo deixaria a primeira perdida.
        s.moving = s.guided.iter().find(|g| g.of == of).cloned();
        if s.moving.is_none() {
            s.moving = Self::new(s, of);
            s.guided.extend(s.moving.clone());
        }
    }
    fn new(s: &State, of: Move) -> Option<Self> {
        let folder = if of.back {
            let (_, at) = s.placed.iter().find(|p| p.0 == of.tool)?;
            at.display().to_string()
        } else {
            // Um nome livre: uma pasta que já existe pode ser de outra pessoa.
            let name = |n: u32| match n {
                1 => format!(r"{}:\{}-cache", of.to, of.tool),
                _ => format!(r"{}:\{}-cache-{n}", of.to, of.tool),
            };
            let free = |p: &String| Path::new(p).symlink_metadata().is_err();
            (1..100).map(name).find(free)?
        };
        Some(Self {
            of,
            folder,
            account: faxina_core::sid()?,
            copied: false,
        })
    }
    /// Serve no PowerShell e no Prompt de Comando.
    pub fn command(&self) -> String {
        let (dir, me, var) = (&self.folder, &self.account, var(self.of.tool));
        if self.of.back {
            // O `reg delete` não avisa o Windows, e os programas reabertos ainda receberiam o valor velho. Um texto vazio
            // apaga a variável; `$null` seria trocado pelo terminal de fora.
            return format!(
                "powershell -NoProfile -Command \"[Environment]::SetEnvironmentVariable('{var}', '', 'User')\""
            );
        }
        // Na raiz de um disco, toda conta do PC pode mexer: outra pessoa trocaria os pacotes guardados. Numa linha só, a
        // variável só muda se a pasta foi criada e fechada. O caminho nunca tem espaço.
        format!(
            "cmd /c \"md {dir} && icacls {dir} /inheritance:r /grant:r *{me}:(OI)(CI)F *S-1-5-18:(OI)(CI)F && setx {var} {dir}\""
        )
    }
}

impl Move {
    pub fn name(&self, l: Lang) -> String {
        let (tool, to) = (self.tool, self.to);
        match (l, self.back) {
            (Lang::Pt, false) => format!("Levar o cache do {tool} para o disco {to}:"),
            (Lang::En, false) => format!("Move the {tool} cache to drive {to}:"),
            (Lang::Pt, true) => format!("Trazer o cache do {tool} de volta para o disco {to}:"),
            (Lang::En, true) => format!("Bring the {tool} cache back to drive {to}:"),
        }
    }
}

/// O que dá para mudar de lugar. Vale a pena levar o cache que está na pasta de costume, no disco do Windows, se outro
/// disco fixo tem mais espaço livre e guarda permissões por pasta (NTFS); e dá para trazer de volta o que uma variável pôs
/// em outro disco. Quem escolheu outra pasta no disco do Windows já sabe mudá-la, e levar perderia essa escolha. O cargo
/// fica de fora: a pasta dele guarda também programas e credenciais.
pub fn movable(s: &State) -> Vec<Move> {
    let Some(here) = s.volumes.first() else {
        return vec![];
    };
    let others = s.volumes[1..]
        .iter()
        .filter(|v| v.ntfs && v.free > here.free);
    let roomy = others.max_by_key(|v| v.free).map(|v| v.letter);
    let one = |tool: &'static str| {
        let placed = s.placed.iter().find(|p| p.0 == tool);
        let (to, back) = if let Some((_, at)) = placed {
            // Sem olhar a lista: logo depois da mudança o cache novo está vazio e não aparece nela.
            let at = at.to_str()?.as_bytes();
            let other =
                at.get(1) == Some(&b':') && !at[0].eq_ignore_ascii_case(&(here.letter as u8));
            other.then_some((here.letter, true))?
        } else {
            let at = s.visible().find(|i| i.id == tool)?.disk?;
            (at == here.letter).then_some((roomy?, false))?
        };
        Some(Move { tool, to, back })
    };
    ["npm", "pip"].into_iter().filter_map(one).collect()
}

/// O botão na linha aberta do npm ou do pip, ou na do cache que ficou para trás.
pub fn button(s: &State, k: &Kit, id: &str) -> Option<El> {
    let m = movable(s)
        .into_iter()
        .find(|m| m.tool == id.trim_end_matches("-old"))?;
    Some(
        Button::new(m.name(s.lang))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Large)
            .on_press(move |s: &mut State| Guide::open(s, m))
            .build(k)
            .key(format!("move-{id}")),
    )
}

pub fn view(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(g) = &s.moving else { return };
    let l = s.lang;
    let (m, tool, folder) = (g.of, g.of.tool, &g.folder);
    let say = |t: String| {
        text(t)
            .font(theme::body())
            .color(k.c.text_base)
            .wrap()
            .w_full()
    };
    let line = g.command();
    let label = match g.copied {
        true => l.t("Copiado", "Copied"),
        false => l.t("Copiar", "Copy"),
    };
    let copy = line.clone();
    let command = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(
            text(line.clone())
                .font(theme::mono())
                .color(k.c.text_base)
                .selectable(true)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(copy.clone());
                    tx.announce(s.lang.t("Copiado", "Copied"), LiveRegion::Polite);
                    if let Some(g) = &mut s.moving {
                        g.copied = true;
                    }
                })
                .build(k)
                .label(format!("{label}: {line}"))
                .key("copy-command"),
        );
    let (what, steps) = match (l, m.back) {
        (Lang::Pt, false) => (
            format!(
                "O Faxina não muda nada sozinho. Você roda um comando, e o {tool} passa a guardar os pacotes no outro disco."
            ),
            [
                format!(
                    "1. Abra o PowerShell ou o Prompt de Comando e rode a linha abaixo. Ela cria a pasta, fecha para outras contas do computador e avisa o {tool}. Se der erro, o {tool} continua como estava."
                ),
                "2. Feche e abra de novo os terminais, o editor e o Faxina. Só então eles usam a pasta nova.".to_owned(),
                format!(
                    "3. Analise de novo. O que ficou no disco antigo aparece como \"Cache antigo do {tool}\", e você limpa por aqui."
                ),
                format!(
                    "Para desfazer depois, aperte Ctrl+K e procure \"cache do {tool}\": a ação passa a trazer o cache de volta."
                ),
            ],
        ),
        (Lang::En, false) => (
            format!(
                "Faxina changes nothing by itself. You run one command, and {tool} starts keeping packages on the other drive."
            ),
            [
                format!(
                    "1. Open PowerShell or Command Prompt and run the line below. It creates the folder, closes it to other accounts on this computer and tells {tool}. If it fails, {tool} stays as it was."
                ),
                "2. Close and reopen your terminals, editor and Faxina. Only then do they use the new folder.".to_owned(),
                format!(
                    "3. Analyze again. What stayed on the old drive shows up as \"Old {tool} cache\", and you can clean it here."
                ),
                format!(
                    "To undo it later, press Ctrl+K and search for \"{tool} cache\": the action will then bring the cache back."
                ),
            ],
        ),
        (Lang::Pt, true) => (
            format!(
                "O Faxina não muda nada sozinho. Você roda um comando, e o {tool} volta a guardar os pacotes na pasta de costume."
            ),
            [
                "1. Abra o PowerShell ou o Prompt de Comando e rode a linha abaixo.".to_owned(),
                "2. Feche e abra de novo os terminais, o editor e o Faxina.".to_owned(),
                format!(
                    "3. O que ficou em {folder} não aparece mais no Faxina. Se a pasta só tem o cache do {tool}, apague-a pelo Explorador de Arquivos."
                ),
                format!("O {tool} baixa de novo os pacotes de que precisar."),
            ],
        ),
        (Lang::En, true) => (
            format!(
                "Faxina changes nothing by itself. You run one command, and {tool} goes back to keeping packages in its usual folder."
            ),
            [
                "1. Open PowerShell or Command Prompt and run the line below.".to_owned(),
                "2. Close and reopen your terminals, editor and Faxina.".to_owned(),
                format!(
                    "3. What stayed in {folder} no longer shows up in Faxina. If the folder only holds the {tool} cache, delete it in File Explorer."
                ),
                format!("{tool} downloads again the packages it needs."),
            ],
        ),
    };
    let [first, second, third, last] = steps;
    let body = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(12.0)
        .child(say(first))
        .child(command)
        .child(say(second))
        .child(say(third))
        .child(say(last).color(k.c.text_muted));
    Dialog::new("move", m.name(l))
        .description(what)
        .width(560.0)
        .fit()
        .body_scrollable(true)
        .open(true)
        .close_button(false)
        .on_close(|s: &mut State| s.moving = None)
        .footer(
            row().w_full().justify_end().child(
                Button::new(l.t("Fechar", "Close"))
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut State| s.moving = None)
                    .build(k)
                    .key("close"),
            ),
        )
        .child(body)
        .build(k, layer);
}
