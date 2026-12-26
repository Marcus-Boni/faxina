//! O que o Faxina lembra entre um uso e outro: o tamanho de cada item, o que cada limpeza devolveu e a última escolha.
//! Fica em `memoria.json`, ao lado das preferências, só neste computador.
use faxina_core::{Item, Report, Size};
use rune::prefs::Prefs;
use std::collections::BTreeMap;

/// (dia, bytes), do mais antigo para o mais novo, um por dia.
type Sizes = BTreeMap<String, Vec<(String, u64)>>;
/// Em cada mês, por item: nome em português e em inglês, bytes devolvidos, em quantos dias foi limpo e o último deles.
type Months = BTreeMap<String, BTreeMap<String, (String, String, u64, u32, String)>>;
/// O dia da última limpeza confirmada e os itens dela.
type Last = Option<(String, Vec<String>)>;

const KEY: &str = "memoria";
/// Variação menor que isto é o dia a dia de um cache, não notícia.
const NOTABLE: u64 = 100 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// O arquivo é de outra versão, ou está preso por outro programa: nada é gravado por cima dele.
    Unread,
    /// Vale só até fechar.
    Unsaved,
}

pub struct Memory {
    store: Prefs,
    /// "2026-12-26". Quem chama diz o dia; aqui ninguém lê o relógio.
    pub today: String,
    sizes: Sizes,
    months: Months,
    last: Last,
    pub trouble: Option<Trouble>,
    /// Um arquivo estragado foi posto de lado, com o nome `memoria.json.bad`, e o histórico recomeçou.
    pub damaged: bool,
}

/// Quanto um item mudou desde um dia anterior.
#[derive(PartialEq, Eq, Debug)]
pub struct Change<'a> {
    pub grew: bool,
    pub by: u64,
    pub since: &'a str,
}

/// Um item que voltou a encher depois de limpo.
#[derive(PartialEq, Eq, Debug)]
pub struct Refill<'a> {
    pub id: &'a str,
    pub pt: &'a str,
    pub en: &'a str,
    pub bytes: u64,
    /// Em quantos dias diferentes foi limpo.
    pub days: u32,
    pub last: &'a str,
}

impl Memory {
    /// Sem arquivo de preferências (cenas e testes), nada é gravado.
    pub fn open(prefs: &Prefs, today: String) -> Self {
        let path = prefs.path().map(|p| p.with_file_name("memoria.json"));
        let store = path
            .as_ref()
            .map_or_else(Prefs::memory, |p| Prefs::at(p.clone()));
        let saved = store.get::<(Sizes, Months, Last)>(KEY);
        // `Prefs` abre vazio o que não consegue ler, e a próxima gravação apagaria o histórico.
        let there = |ext: &str| {
            path.as_ref()
                .is_some_and(|p| p.with_extension(ext).exists())
        };
        let unread = saved.is_none() && there("json");
        let damaged = there("json.bad");
        let (sizes, months, last) = saved.unwrap_or_default();
        Self {
            store,
            today,
            sizes,
            months,
            last,
            trouble: unread.then_some(Trouble::Unread),
            damaged,
        }
    }

    /// Tudo em uma chave só: ou grava inteiro, ou não grava.
    fn save(&mut self) {
        if self.trouble == Some(Trouble::Unread) {
            return;
        }
        let all = (self.sizes.clone(), self.months.clone(), self.last.clone());
        let saved = self.store.set(KEY, &all);
        if let Err(e) = &saved {
            eprintln!("histórico: {e}");
        }
        self.trouble = saved.is_err().then_some(Trouble::Unsaved);
    }

    // ---- o que cresceu ----

    /// Guarda os tamanhos de uma análise completa. "Até tanto" é um teto: comparar dois deles inventaria crescimento.
    pub fn saw(&mut self, items: &[Item]) {
        let Some(now) = days(&self.today) else { return };
        for i in items {
            let Size::Exact(bytes) = i.size else { continue };
            let line = self.sizes.entry(i.id.clone()).or_default();
            // Uma medida por dia. Também tira datas à frente, de um relógio que estava errado.
            line.retain(|(day, _)| *day < self.today);
            line.push((self.today.clone(), bytes));
            line.drain(..base(line, now));
        }
        let recent = |day: &str| days(day).is_some_and(|d| now - d < 365);
        self.sizes
            .retain(|_, line| line.last().is_some_and(|(day, _)| recent(day)));
        self.save();
    }

    pub fn change(&self, i: &Item) -> Option<Change<'_>> {
        let (Size::Exact(now), Some(today)) = (i.size, days(&self.today)) else {
            return None;
        };
        let line = self.sizes.get(&i.id)?;
        let line = &line[..line.partition_point(|(day, _)| *day < self.today)];
        let (since, was) = line.get(base(line, today))?;
        let by = now.abs_diff(*was);
        (by >= NOTABLE).then_some(Change {
            grew: now > *was,
            by,
            since,
        })
    }

    // ---- histórico ----

    /// O que a pessoa confirmou, gravado antes de a limpeza começar.
    pub fn confirmed(&mut self, ids: Vec<String>) {
        self.last = Some((self.today.clone(), ids));
        self.save();
    }
    pub fn last(&self) -> Option<&(String, Vec<String>)> {
        self.last.as_ref()
    }

    /// Soma o que foi medido saindo de cada item, mesmo em uma limpeza interrompida ou com erro.
    pub fn cleaned(&mut self, asked: &[Item], r: &Report) {
        let Some(month) = self.today.get(..7).map(str::to_owned) else {
            return;
        };
        let freed: Vec<_> = r.steps.iter().filter(|x| x.freed > 0).collect();
        if freed.is_empty() {
            return;
        }
        let month = self.months.entry(month).or_default();
        for x in freed {
            let e = month.entry(x.id.clone()).or_default();
            (e.0, e.1) = (x.name.pt.to_string(), x.name.en.to_string());
            e.2 += x.freed;
            if e.4 != self.today {
                e.3 += 1;
                e.4.clone_from(&self.today);
            }
            // A comparação recomeça do que sobrou. Sem isto, o próximo aviso seria "diminuiu".
            let size = asked.iter().find(|i| i.id == x.id).map(|i| i.size);
            if let Some(Size::Exact(was)) = size {
                let left = (self.today.clone(), was.saturating_sub(x.freed));
                self.sizes.insert(x.id.clone(), vec![left]);
            } else {
                self.sizes.remove(&x.id);
            }
        }
        self.save();
    }

    /// (mês, bytes devolvidos), do mais novo para o mais antigo.
    pub fn months(&self) -> Vec<(&str, u64)> {
        let sum = |items: &BTreeMap<_, (_, _, u64, _, _)>| items.values().map(|e| e.2).sum();
        let all = self.months.iter().rev();
        all.map(|(m, items)| (m.as_str(), sum(items))).collect()
    }

    /// O que foi limpo em dois dias ou mais, do que mais volta para o que menos volta.
    pub fn refills(&self) -> Vec<Refill<'_>> {
        let mut all: BTreeMap<&str, Refill> = BTreeMap::new();
        for (id, (pt, en, bytes, days, last)) in self.months.values().flatten() {
            let r = all.entry(id).or_insert(Refill {
                id,
                pt,
                en,
                bytes: 0,
                days: 0,
                last,
            });
            // Os meses vêm em ordem: valem o nome e o dia mais novos.
            *r = Refill {
                pt,
                en,
                last,
                bytes: r.bytes + bytes,
                days: r.days + days,
                ..*r
            };
        }
        let mut all: Vec<_> = all.into_values().filter(|r| r.days > 1).collect();
        all.sort_by(|a, b| (b.days, b.bytes, a.id).cmp(&(a.days, a.bytes, b.id)));
        all
    }
}

/// Com que medida comparar: a mais nova de uma semana ou mais, para quem abre todo dia não comparar só com ontem. Se
/// não há nenhuma, a mais antiga.
fn base(line: &[(String, u64)], now: i64) -> usize {
    let week = |(day, _): &(String, u64)| days(day).is_some_and(|d| now - d >= 7);
    line.iter().rposition(week).unwrap_or(0)
}

/// "2026-12-26" em dias corridos, para saber a distância entre duas datas.
fn days(day: &str) -> Option<i64> {
    let mut parts = day.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    // O ano começa em março, e o dia a mais do bissexto fica no fim dele.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    Some(y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes;
    use faxina_core::{StepResult, Text};

    const MB: u64 = 1 << 20;

    fn memory() -> Memory {
        Memory::open(&Prefs::memory(), String::new())
    }
    fn item(id: &str, size: Size) -> Item {
        let mut s = crate::state::State::new(Prefs::memory(), crate::lang::Lang::Pt);
        scenes::results(&mut s);
        let any = s.items.remove(0);
        Item {
            id: id.into(),
            size,
            ..any
        }
    }
    fn exact(mb: u64) -> Vec<Item> {
        vec![item("a", Size::Exact(mb * MB))]
    }
    fn report(steps: &[(&str, u64)]) -> Report {
        let step = |(id, mb): &(&str, u64)| StepResult {
            id: (*id).into(),
            name: Text::new("nome", "name"),
            freed: mb * MB,
            ..Default::default()
        };
        Report {
            steps: steps.iter().map(step).collect(),
            ..Default::default()
        }
    }
    impl Memory {
        fn on(&mut self, day: &str) -> &mut Self {
            self.today = day.into();
            self
        }
        /// (cresceu, MB, desde)
        fn said(&self, mb: u64) -> Option<(bool, u64, &str)> {
            let c = self.change(&exact(mb)[0])?;
            Some((c.grew, c.by / MB, c.since))
        }
    }

    #[test]
    fn growth_compares_with_a_week_ago_or_the_oldest() {
        let mut m = memory();
        assert_eq!(m.on("2026-12-01").said(500), None);
        m.saw(&exact(1000));
        // No mesmo dia não há com o que comparar.
        assert_eq!(m.said(5000), None);
        // Só uma medida de poucos dias atrás: é a que há.
        assert_eq!(
            m.on("2026-12-04").said(1300),
            Some((true, 300, "2026-12-01"))
        );
        for (day, mb) in [("2026-12-04", 1300), ("2026-12-10", 1500)] {
            m.on(day).saw(&exact(mb));
        }
        // 04 já tem mais de uma semana, e é mais novo que 01.
        assert_eq!(
            m.on("2026-12-12").said(1600),
            Some((true, 300, "2026-12-04"))
        );
        assert_eq!(m.said(1000), Some((false, 300, "2026-12-04")));
        assert_eq!(m.said(1350), None); // 50 MB não é notícia
        m.saw(&exact(1600));
        assert_eq!(m.sizes["a"].len(), 3); // o que ficou velho demais saiu
        assert_eq!(m.said(1600), Some((true, 300, "2026-12-04")));
    }

    #[test]
    fn an_upper_limit_is_never_compared() {
        let mut m = memory();
        m.on("2026-12-01")
            .saw(&[item("a", Size::UpTo(100 * MB)), item("b", Size::Unknown)]);
        assert!(m.sizes.is_empty());
        m.saw(&exact(100));
        m.on("2026-12-12");
        assert_eq!(m.change(&item("a", Size::UpTo(900 * MB))), None);
        assert!(m.said(900).is_some());
    }

    #[test]
    fn one_measure_a_day_and_none_from_the_future_or_a_year_ago() {
        let mut m = memory();
        m.on("2026-12-20").saw(&exact(100));
        m.saw(&exact(300));
        assert_eq!(m.sizes["a"], [("2026-12-20".to_owned(), 300 * MB)]);
        // O relógio estava adiantado e foi acertado.
        m.on("2026-12-10");
        assert_eq!(m.said(900), None);
        m.saw(&exact(100));
        assert_eq!(m.sizes["a"], [("2026-12-10".to_owned(), 100 * MB)]);
        m.on("2027-12-10").saw(&[]);
        assert!(m.sizes.is_empty());
    }

    #[test]
    fn a_cleanup_restarts_the_comparison() {
        let mut m = memory();
        m.on("2026-12-01").saw(&exact(5000));
        m.on("2026-12-12").saw(&exact(6000));
        m.cleaned(&exact(6000), &report(&[("a", 5900)]));
        // Voltou a encher desde a limpeza, e não "diminuiu" desde o dia 1.
        assert_eq!(
            m.on("2026-12-14").said(900),
            Some((true, 800, "2026-12-12"))
        );
        // Sem tamanho certo não se sabe quanto sobrou.
        m.cleaned(&[item("a", Size::UpTo(900 * MB))], &report(&[("a", 100)]));
        assert_eq!(m.on("2026-12-30").said(9000), None);
    }

    #[test]
    fn history_adds_up_what_each_item_gave_back() {
        let mut m = memory();
        m.on("2026-11-30")
            .cleaned(&[], &report(&[("a", 100), ("b", 10), ("vazio", 0)]));
        // Duas vezes no mesmo dia contam como um dia.
        m.on("2026-12-02").cleaned(&[], &report(&[("a", 5)]));
        m.cleaned(&[], &report(&[("a", 7), ("c", 900)]));
        m.on("2027-01-01").cleaned(&[], &report(&[("c", 1)]));
        let months = m.months();
        let months: Vec<_> = months.iter().map(|(m, b)| (*m, b / MB)).collect();
        assert_eq!(months, [("2027-01", 1), ("2026-12", 912), ("2026-11", 110)]);
        let back: Vec<_> = m
            .refills()
            .iter()
            .map(|r| (r.id, r.bytes / MB, r.days, r.last))
            .collect();
        assert_eq!(
            back,
            [("c", 901, 2, "2027-01-01"), ("a", 112, 2, "2026-12-02")]
        );
        // Nada liberado não vira um mês vazio.
        m.on("2027-02-01").cleaned(&[], &report(&[("a", 0)]));
        assert_eq!(m.months().len(), 3);
    }

    #[test]
    fn it_survives_closing_and_is_never_written_over_when_unreadable() {
        let dir = std::env::temp_dir().join(format!("faxina-memoria-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("memoria.json");
        let open = || Memory::open(&Prefs::at(dir.join("prefs.json")), "2026-12-12".into());
        let mut m = open();
        assert_eq!(m.trouble, None);
        m.saw(&exact(500));
        m.confirmed(vec!["a".into()]);
        m.cleaned(&exact(500), &report(&[("a", 500)]));
        let m = open();
        assert_eq!((m.trouble, m.months()), (None, vec![("2026-12", 500 * MB)]));
        assert_eq!(m.last().unwrap().1, ["a"]);
        assert!(!m.damaged);
        // De outra versão, com outro formato.
        let other = r#"{"memoria": 7}"#;
        std::fs::write(&file, other).unwrap();
        let mut m = open();
        assert_eq!((m.trouble, m.damaged), (Some(Trouble::Unread), false));
        m.saw(&exact(1));
        m.confirmed(vec![]);
        m.cleaned(&exact(500), &report(&[("a", 500)]));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
        // Na tela, o que houve desde que o Faxina abriu.
        assert_eq!(m.months().len(), 1);
        // Estragado: vai para o lado e o histórico recomeça.
        std::fs::write(&file, "{ quebrado").unwrap();
        let mut m = open();
        assert_eq!((m.trouble, m.damaged), (None, true));
        m.saw(&exact(1));
        let aside = std::fs::read_to_string(dir.join("memoria.json.bad")).unwrap();
        assert_eq!(aside, "{ quebrado");
        // Sem lugar para gravar: vale até fechar, e a próxima gravação leva tudo.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let mut m = open();
        m.trouble = None;
        m.confirmed(vec!["b".into()]);
        assert_eq!(m.trouble, Some(Trouble::Unsaved));
        std::fs::remove_dir(&file).unwrap();
        m.saw(&exact(500));
        assert_eq!(m.trouble, None);
        assert_eq!(open().last().unwrap().1, ["b"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn days_cross_leap_years_and_new_year() {
        let gap = |a: &str, b: &str| days(b).unwrap() - days(a).unwrap();
        assert_eq!(gap("2026-12-31", "2027-01-01"), 1);
        assert_eq!(gap("2028-02-28", "2028-03-01"), 2);
        assert_eq!(gap("2027-02-28", "2027-03-01"), 1);
        assert_eq!(gap("2026-01-01", "2027-01-01"), 365);
        assert_eq!(gap("2026-12-01", "2026-12-26"), 25);
        assert_eq!(days("ontem"), None);
        assert_eq!(days("2026-12"), None);
    }
}
