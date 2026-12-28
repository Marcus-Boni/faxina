//! Tirar uma linha de uma lista de Ajustes, e voltar atrás.
use super::{Flow, State};
use crate::ui::clean::shown;
use faxina_core::{Rule, Text};
use rune::{LiveRegion, Tx};

type Undo = Box<dyn FnOnce(&mut State, &mut Tx) + Send>;

/// A última linha que saiu de uma lista. Vale até a lista mudar de novo ou a pessoa sair de Ajustes.
pub struct Removed {
    pub what: Text,
    /// Devolve a lista inteira de antes, com os dias e na mesma ordem.
    undo: Undo,
}

impl State {
    pub fn remove_root(&mut self, i: usize, tx: &mut Tx) {
        let (before, mut v) = (self.roots.clone(), self.roots().to_vec());
        if i >= v.len() {
            return;
        }
        let what = Text::same(shown(&v.remove(i)));
        let last = i == v.len();
        self.set_roots(v, tx);
        self.removed("roots", what, last, tx, |s, tx| match before {
            Some(v) => s.set_roots(v, tx),
            // Estava no automático: gravar a lista de volta desligaria a detecção sem a pessoa saber.
            None => s.detect_roots(tx),
        });
    }
    pub fn remove_limit(&mut self, i: usize, tx: &mut Tx) {
        let (before, mut v) = (self.limits.clone(), self.limits.clone());
        if self.cleaning() || i >= v.len() {
            return;
        }
        let what = Text::same(shown(&v.remove(i).0));
        let last = i == v.len();
        self.set_limits(v, tx);
        self.removed("limits", what, last, tx, |s, tx| s.set_limits(before, tx));
    }
    pub fn remove_protected(&mut self, i: usize, tx: &mut Tx) {
        let (before, mut v) = (self.protected.clone(), self.protected.clone());
        if self.cleaning() || i >= v.len() {
            return;
        }
        let what = Text::same(shown(&v.remove(i)));
        let last = i == v.len();
        self.set_protected(v, tx);
        self.removed("protected", what, last, tx, |s, tx| {
            s.set_protected(before, tx)
        });
    }
    pub fn remove_rule(&mut self, i: usize, tx: &mut Tx) {
        let (before, mut v) = (self.rules.clone(), self.rules.clone());
        if self.cleaning() || i >= v.len() {
            return;
        }
        let what = rule_name(&v.remove(i));
        let last = i == v.len();
        self.set_rules(v, tx);
        self.removed("rules", what, last, tx, |s, tx| s.set_rules(before, tx));
    }

    fn cleaning(&self) -> bool {
        matches!(self.flow, Flow::Cleaning(_))
    }
    fn removed(
        &mut self,
        list: &'static str,
        what: Text,
        last: bool,
        tx: &mut Tx,
        undo: impl FnOnce(&mut State, &mut Tx) + Send + 'static,
    ) {
        let said = self.lang.t("Tirada da lista", "Removed from the list");
        tx.announce(
            format!("{said}: {}", self.lang.text(&what)),
            LiveRegion::Polite,
        );
        let undo = Box::new(undo);
        self.removed.insert(list, Removed { what, undo });
        // A linha de baixo sobe para o lugar da que saiu e fica com o foco. Sem linha de baixo, ele iria se perder.
        if last {
            tx.focus_when_shown(format!("{list}-undo"), tx.focus_visible());
        }
    }
    pub fn undo_removal(&mut self, list: &'static str, tx: &mut Tx) {
        // Durante uma limpeza estas listas não mudam, e o desfazer não pode se gastar à toa.
        if list != "roots" && self.cleaning() {
            return;
        }
        if let Some(was) = self.removed.remove(list) {
            (was.undo)(self, tx);
            tx.focus(format!("{list}-add"), tx.focus_visible());
        }
    }
}

pub fn rule_name(r: &Rule) -> Text {
    Text {
        pt: format!("{} ao lado de {}", r.folder, r.beside).into(),
        en: format!("{} next to {}", r.folder, r.beside).into(),
    }
}
