//! Guia para levar o cache do npm ou do pip a outro disco. O Faxina só ensina: quem muda é a pessoa.
use crate::lang::Lang;
use crate::state::State;
use crate::theme;
use rune::{El, LiveRegion, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit};

/// Qual cache, e para onde.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Move {
    tool: &'static str,
    to: char,
}

/// O guia aberto, com o que os comandos precisam.
#[derive(Clone, PartialEq, Debug)]
pub struct Guide {
    pub of: Move,
    pub folder: String,
    /// O SID da conta, única dona da pasta nova.
    pub account: String,
    /// O último comando copiado.
    pub copied: Option<usize>,
}

impl Guide {
    /// Escolhe um nome livre: uma pasta que já existe pode ser de outra pessoa.
    pub fn open(of: Move) -> Option<Self> {
        let name = |n: u32| match n {
            1 => format!(r"{}:\{}-cache", of.to, of.tool),
            _ => format!(r"{}:\{}-cache-{n}", of.to, of.tool),
        };
        let free = |p: &String| std::path::Path::new(p).symlink_metadata().is_err();
        Some(Self {
            of,
            folder: (1..100).map(name).find(free)?,
            account: faxina_core::sid()?,
            copied: None,
        })
    }
    /// Levar e trazer de volta. Servem no PowerShell e no Prompt de Comando.
    pub fn commands(&self) -> [String; 2] {
        let (dir, me, var) = (&self.folder, &self.account, self.of.var());
        [
            // Na raiz de um disco, toda conta do PC pode mexer: outra pessoa trocaria os pacotes guardados.
            format!(
                "md \"{dir}\"\nicacls \"{dir}\" /inheritance:r /grant:r \"*{me}:(OI)(CI)F\" \"*S-1-5-18:(OI)(CI)F\"\nsetx {var} \"{dir}\""
            ),
            format!(r"reg delete HKCU\Environment /v {var} /f"),
        ]
    }
}

impl Move {
    fn var(&self) -> &'static str {
        match self.tool {
            "npm" => "NPM_CONFIG_CACHE",
            _ => "PIP_CACHE_DIR",
        }
    }
    pub fn name(&self, l: Lang) -> String {
        match l {
            Lang::Pt => format!("Levar o cache do {} para o disco {}:", self.tool, self.to),
            Lang::En => format!("Move the {} cache to drive {}:", self.tool, self.to),
        }
    }
}

/// O que vale a pena levar: o cache que está no disco do Windows, se outro disco fixo tem mais espaço livre e guarda
/// permissões por pasta (NTFS). O cargo fica
/// de fora: a pasta dele guarda também programas e credenciais.
pub fn movable(s: &State) -> Vec<Move> {
    let Some(here) = s.volumes.first() else {
        return vec![];
    };
    let others = s.volumes[1..]
        .iter()
        .filter(|v| v.ntfs && v.free > here.free);
    let Some(to) = others.max_by_key(|v| v.free) else {
        return vec![];
    };
    ["npm", "pip"]
        .into_iter()
        .filter(|id| {
            s.visible()
                .any(|i| i.id == *id && i.disk == Some(here.letter))
        })
        .map(|tool| Move {
            tool,
            to: to.letter,
        })
        .collect()
}

/// O botão na linha aberta do npm ou do pip.
pub fn button(s: &State, k: &Kit, id: &str) -> Option<El> {
    let m = movable(s).into_iter().find(|m| m.tool == id)?;
    Some(
        Button::new(m.name(s.lang))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Large)
            .on_press(move |s: &mut State| s.moving = Guide::open(m))
            .build(k)
            .key(format!("move-{id}")),
    )
}

pub fn view(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(g) = &s.moving else { return };
    let l = s.lang;
    let (m, tool) = (g.of, g.of.tool);
    let say = |t: String| {
        text(t)
            .font(theme::body())
            .color(k.c.text_base)
            .wrap()
            .w_full()
    };
    let [go, back] = g.commands();
    let command = |i: usize, line: String| {
        let copied = g.copied == Some(i);
        let label = match copied {
            true => l.t("Copiado", "Copied"),
            false => l.t("Copiar", "Copy"),
        };
        let copy = line.clone();
        row()
            .key(format!("cmd-{i}"))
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
                            g.copied = Some(i);
                        }
                    })
                    .build(k)
                    .label(format!("{label}: {line}"))
                    .key("copy"),
            )
    };
    let steps = match l {
        Lang::Pt => [
            format!(
                "1. Abra o PowerShell ou o Prompt de Comando e rode as três linhas. Elas criam a pasta, fecham para outras contas do computador e avisam o {tool}:"
            ),
            format!(
                "2. Feche e abra de novo os terminais, o editor e o Faxina. Só então eles usam a pasta nova."
            ),
            format!(
                "3. Analise de novo. O que ficou no disco antigo aparece como \"Cache antigo do {tool}\", e você limpa por aqui."
            ),
            "Para voltar ao lugar de antes, rode e reabra tudo:".to_owned(),
        ],
        Lang::En => [
            format!(
                "1. Open PowerShell or Command Prompt and run the three lines. They create the folder, close it to other accounts on this computer and tell {tool}:"
            ),
            format!(
                "2. Close and reopen your terminals, editor and Faxina. Only then do they use the new folder."
            ),
            format!(
                "3. Analyze again. What stayed on the old drive shows up as \"Old {tool} cache\", and you can clean it here."
            ),
            "To go back to the previous place, run this and reopen everything:".to_owned(),
        ],
    };
    let [first, second, third, undo] = steps;
    let body = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(12.0)
        .child(say(first))
        .child(command(0, go))
        .child(say(second))
        .child(say(third))
        .child(say(undo).color(k.c.text_muted))
        .child(command(1, back));
    Dialog::new("move", m.name(l))
        .description(match l {
            Lang::Pt => format!("O Faxina não muda nada sozinho. Você roda os comandos, e o {tool} passa a guardar os pacotes no outro disco."),
            Lang::En => format!("Faxina changes nothing by itself. You run the commands, and {tool} starts keeping packages on the other drive."),
        })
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
