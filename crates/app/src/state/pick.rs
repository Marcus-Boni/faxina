//! O que a lista mostra e como ela é escolhida: busca, grupos, ordem e meta de espaço.
use super::{Flow, State};
use crate::map;
use faxina_core::{Group, Item, Risk, Size};
use rune::TextEdit;
use rune_kit::search::Fold;
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeSet, HashMap};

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
    /// O que ela marcaria se os programas abertos fossem fechados.
    pub closing: u64,
}

/// Uma escolha pronta, que troca a seleção inteira.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    /// O que já vem marcado: o que é seguro apagar, sem nada para fechar antes.
    Quick,
    /// Os itens da última limpeza confirmada.
    Last,
}
impl Preset {
    pub const ALL: [Preset; 2] = [Preset::Quick, Preset::Last];
}

/// A escolha de antes de uma escolha pronta, para "Desfazer".
pub struct Before {
    checked: BTreeSet<String>,
    touched: BTreeSet<String>,
    refused: BTreeSet<String>,
}

/// O que aconteceu com os itens da última limpeza na lista de agora.
#[derive(PartialEq, Eq, Debug, Default)]
pub struct Returned {
    pub on: usize,
    /// Só entram marcados um a um.
    pub by_hand: usize,
    /// Bloqueados ou de um grupo oculto.
    pub barred: usize,
    pub gone: usize,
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
            || self.placed(i, self.search.text.trim())
    }
    /// Com um caminho na busca, o que o item limpa está dentro dele, ou o contém.
    fn placed(&self, i: &Item, path: &str) -> bool {
        if !path.contains('\\') {
            return false;
        }
        let mut real = self.explore.why.seats.get(&i.id).into_iter().flatten();
        let mut said = i.places.iter().map(|p| p.path.to_string_lossy());
        said.any(|p| map::nested(&p, path)) || real.any(|p| map::nested(p, path))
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
        self.paint();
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
    /// O que serve para a meta e ainda não está marcado, até o que depende de fechar um programa.
    fn useful(&self) -> impl Iterator<Item = &Item> {
        self.visible()
            .filter(|i| self.counts(i) && Self::in_bulk(i))
            .filter(|i| !self.checked.contains(&i.id) && !self.refused.contains(&i.id))
    }
    /// O que a meta pode marcar, do mais seguro ao que dá mais trabalho refazer.
    fn candidates(&self) -> Vec<&Item> {
        let free = self.useful().filter(|i| i.close_first.is_empty());
        let mut v: Vec<&Item> = free.collect();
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
        self.before = None;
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
            closing: {
                let open = self.useful().filter(|i| !i.close_first.is_empty());
                open.map(|i| i.size.bytes()).sum()
            },
        })
    }
    /// A pessoa mexeu nesta linha: daqui em diante a escolha é dela, não da meta.
    pub(super) fn own(&mut self, id: &str, on: bool) {
        self.hands_on = true;
        self.before = None;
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

    // ---- escolhas prontas ----

    /// O que uma escolha pronta marca agora. Passa pela mesma trava de "marcar tudo": o que perde dados, o que só
    /// entra à mão e o que está oculto ou bloqueado nunca volta marcado sozinho.
    pub fn preset(&self, p: Preset) -> BTreeSet<String> {
        let last: BTreeSet<&String> = self.last_ids().iter().collect();
        self.visible()
            .filter(|i| Self::in_bulk(i))
            .filter(|i| match p {
                Preset::Quick => i.preselect,
                Preset::Last => last.contains(&i.id),
            })
            .map(|i| i.id.clone())
            .collect()
    }
    fn last_ids(&self) -> &[String] {
        self.memory.last().map_or(&[], |(_, ids)| ids)
    }
    pub fn can_choose(&self, p: Preset) -> bool {
        self.analyzing.is_none() && matches!(self.flow, Flow::Pick) && !self.preset(p).is_empty()
    }
    /// A escolha pronta que descreve o que está marcado agora. Se as duas dão no mesmo, vale a que a pessoa pediu.
    pub fn chosen_preset(&self) -> Option<Preset> {
        if self.goal.is_some() {
            return None;
        }
        let now: BTreeSet<String> = self.chosen().map(|i| i.id.clone()).collect();
        let same = |p: &Preset| !now.is_empty() && self.preset(*p) == now;
        self.asked_for
            .into_iter()
            .chain(Preset::ALL)
            .find(|p| same(p))
    }
    /// Troca a seleção inteira, inclusive o que a pessoa marcou à mão: por isso há "Desfazer".
    pub fn choose(&mut self, p: Preset) {
        if !self.can_choose(p) || self.chosen_preset() == Some(p) {
            return;
        }
        self.drop_goal();
        self.search = TextEdit::default();
        let before = Before {
            checked: std::mem::take(&mut self.checked),
            touched: self.touched.clone(),
            refused: self.refused.clone(),
        };
        self.checked = self.preset(p);
        self.refused.retain(|id| !self.checked.contains(id));
        // Daqui em diante a escolha é da pessoa: refazer a lista por causa de um ajuste não a muda.
        self.touched.extend(self.items.iter().map(|i| i.id.clone()));
        self.hands_on = true;
        self.before = Some(before);
        self.asked_for = Some(p);
    }
    pub fn undo_choice(&mut self) {
        let Some(b) = self.before.take() else { return };
        self.drop_goal();
        (self.checked, self.touched, self.refused) = (b.checked, b.touched, b.refused);
        self.asked_for = None;
    }
    pub fn can_undo_choice(&self) -> bool {
        self.before.is_some() && matches!(self.flow, Flow::Pick)
    }
    /// Por que a última limpeza não voltou inteira.
    pub fn returned(&self) -> Returned {
        let here: HashMap<&String, &Item> = self.items.iter().map(|i| (&i.id, i)).collect();
        let mut r = Returned::default();
        for id in self.last_ids() {
            match here.get(id) {
                None => r.gone += 1,
                Some(i) if self.hidden.contains(&i.group) || !Self::selectable(i) => r.barred += 1,
                Some(i) if !Self::in_bulk(i) => r.by_hand += 1,
                Some(_) => r.on += 1,
            }
        }
        r
    }

    // ---- pastas protegidas ----

    /// Vale para a lista toda, não só para os projetos. O que a pessoa já escolheu continua escolhido.
    pub fn set_protected(&mut self, folders: Vec<std::path::PathBuf>, tx: &mut rune::Tx) {
        // Uma limpeza em andamento segue com a lista que foi confirmada.
        if matches!(self.flow, Flow::Cleaning(_)) {
            return;
        }
        let v: Vec<String> = folders.iter().map(|p| p.display().to_string()).collect();
        self.removed.remove("protected");
        self.unsaved = !self.save("protegidas", &v);
        self.protected = folders;
        self.partial = true;
        self.refresh(tx);
    }
}
