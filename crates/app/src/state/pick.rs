//! O que a lista mostra e como ela é escolhida: busca, grupos, ordem e meta de espaço.
use super::{Flow, State};
use faxina_core::{Group, Item, Risk, Size};
use rune::TextEdit;
use rune_kit::search::Fold;
use std::cmp::{Ordering, Reverse};

/// Ordem das linhas dentro de cada grupo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    Size,
    Name,
    Idle,
}
impl Order {
    pub const ALL: [Order; 3] = [Order::Size, Order::Name, Order::Idle];
    fn saved(self) -> &'static str {
        match self {
            Order::Size => "tamanho",
            Order::Name => "nome",
            Order::Idle => "parado",
        }
    }
    pub fn from_saved(s: Option<String>) -> Self {
        let same = |o: &Order| s.as_deref() == Some(o.saved());
        Self::ALL.into_iter().find(same).unwrap_or(Order::Size)
    }
}

pub struct Goal {
    pub target: u64,
    /// O que a meta marcou. O que a pessoa marcou não entra aqui, e por isso nunca é desmarcado por ela.
    added: Vec<String>,
}

/// O que falta para a meta, e se ainda há algo na lista que ela possa marcar.
#[derive(PartialEq, Eq, Debug)]
pub struct Missing {
    pub bytes: u64,
    pub more: bool,
}

pub const GOALS: [u64; 3] = [10 << 30, 20 << 30, 30 << 30];

impl State {
    /// O que pode ser limpo: um grupo oculto também fica fora da limpeza, para nada sair sem ter aparecido.
    pub fn visible(&self) -> impl Iterator<Item = &Item> {
        self.items
            .iter()
            .filter(|i| !self.hidden.contains(&i.group))
    }
    /// As linhas na tela. A busca só esconde linhas; não muda o que está marcado.
    pub fn rows(&self) -> impl Iterator<Item = &Item> {
        self.visible().filter(|i| self.found(i))
    }
    fn found(&self, i: &Item) -> bool {
        let has = |t: &str| Fold::default().contains(t, &self.search.text);
        // Os projetos levam a pasta no id: dá para achar um cliente ou uma pasta inteira.
        let place = (i.group == Group::Projects).then(|| i.id.split_once(':'));
        has(self.lang.text(&i.name))
            || has(self.lang.group(i.group))
            || place.flatten().is_some_and(|(_, root)| has(root))
    }
    /// Marcados que a busca escondeu.
    pub fn out_of_search(&self) -> usize {
        self.chosen().filter(|i| !self.found(i)).count()
    }

    pub fn show_group(&mut self, g: Group, on: bool) {
        if on {
            self.hidden.remove(&g);
        } else {
            self.hidden.insert(g);
        }
        self.keep_hidden();
    }
    pub fn show_all_groups(&mut self) {
        self.hidden.clear();
        self.keep_hidden();
    }
    fn keep_hidden(&mut self) {
        // A simulação aberta foi feita com outros grupos.
        self.discard();
        let v: Vec<String> = self.hidden.iter().map(|g| format!("{g:?}")).collect();
        self.save("ocultos", &v);
    }

    pub fn set_compact(&mut self, on: bool) {
        self.compact = on;
        self.save("compacta", &on);
    }

    /// Vale na hora, mesmo com a lista já mexida: foi a pessoa que pediu.
    pub fn set_order(&mut self, order: Order) {
        self.order = order;
        self.hands_on = false;
        self.arrange();
        self.save("ordem", &order.saved().to_owned());
    }
    pub(super) fn arrange(&mut self) {
        let (lang, order) = (self.lang, self.order);
        self.items.sort_by(|a, b| {
            let name = |i: &Item| lang.text(&i.name).to_lowercase();
            a.group
                .cmp(&b.group)
                .then_with(|| match order {
                    Order::Size => Ordering::Equal,
                    Order::Name => name(a).cmp(&name(b)),
                    Order::Idle => b.idle_days.cmp(&a.idle_days),
                })
                .then_with(|| b.size.bytes().cmp(&a.size.bytes()))
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    // ---- meta de espaço ----

    fn system_disk(&self) -> Option<char> {
        self.volumes.first().map(|v| v.letter)
    }
    /// Só conta o que tem tamanho certo e volta ao disco do Windows; "até tanto" não garante espaço.
    fn counts(&self, i: &Item) -> bool {
        matches!(i.size, Size::Exact(_)) && i.disk.is_some() && i.disk == self.system_disk()
    }
    fn on_the_way(&self) -> u64 {
        let sure = self.chosen().filter(|i| self.counts(i));
        sure.map(|i| i.size.bytes()).sum()
    }
    /// O que a meta pode marcar, do mais seguro ao que dá mais trabalho refazer.
    fn candidates(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self
            .visible()
            .filter(|i| self.counts(i) && Self::in_bulk(i) && i.close_first.is_empty())
            .filter(|i| !self.checked.contains(&i.id) && !self.refused.contains(&i.id))
            .collect();
        v.sort_by_key(|i| {
            let idle = i.idle_days.filter(|_| i.risk != Risk::Safe);
            (i.risk, Reverse(idle), Reverse(i.size.bytes()), &i.id)
        });
        v
    }
    pub fn can_aim(&self) -> bool {
        self.analyzing.is_none()
            && matches!(self.flow, Flow::Pick)
            && self.system_disk().is_some()
            && self.visible().next().is_some()
    }
    /// Marca do mais seguro ao menos seguro até o disco do Windows ganhar `target` bytes.
    pub fn aim(&mut self, target: u64) {
        if !self.can_aim() {
            return;
        }
        self.drop_goal();
        // Com a busca ligada, o que a meta marcasse poderia não aparecer.
        self.search = TextEdit::default();
        let mut sum = self.on_the_way();
        let mut added = vec![];
        for i in self.candidates() {
            if sum >= target {
                break;
            }
            sum += i.size.bytes();
            added.push(i.id.clone());
        }
        self.checked.extend(added.iter().cloned());
        self.goal = Some(Goal { target, added });
    }
    /// Desmarca só o que a meta marcou.
    pub fn drop_goal(&mut self) {
        for id in self.goal.take().into_iter().flat_map(|g| g.added) {
            self.checked.remove(&id);
        }
    }
    /// `None` quando a meta foi atingida.
    pub fn missing(&self, g: &Goal) -> Option<Missing> {
        let bytes = g.target.saturating_sub(self.on_the_way());
        (bytes > 0).then(|| Missing {
            bytes,
            more: !self.candidates().is_empty(),
        })
    }
    /// A pessoa mexeu nesta linha: daqui em diante a escolha é dela, não da meta.
    pub(super) fn own(&mut self, id: &str, on: bool) {
        self.hands_on = true;
        self.touched.insert(id.to_owned());
        if on {
            self.refused.remove(id);
        } else {
            self.refused.insert(id.to_owned());
        }
        if let Some(g) = &mut self.goal {
            g.added.retain(|x| x != id);
        }
    }

    // ---- pastas protegidas ----

    /// Vale para a lista toda, não só para os projetos. O que a pessoa já escolheu continua escolhido.
    pub fn set_protected(&mut self, folders: Vec<std::path::PathBuf>, tx: &mut rune::Tx) {
        // Uma limpeza em andamento segue com a lista que foi confirmada.
        if matches!(self.flow, Flow::Cleaning(_)) {
            return;
        }
        let v: Vec<String> = folders.iter().map(|p| p.display().to_string()).collect();
        self.unsaved = !self.save("protegidas", &v);
        self.protected = folders;
        self.partial = true;
        // Depois de uma limpeza não há escolha para guardar: a lista começa de novo.
        self.keep = !matches!(self.flow, Flow::Done(_));
        self.refresh(tx);
    }
}
