//! O que o Faxina lembra entre um uso e outro: o tamanho de cada item, o que cada limpeza devolveu e a última escolha.
//! Fica em `memoria.json`, ao lado das preferências, só neste computador.
use faxina_core::{Config, Group, Item, Report, Size, Volume};
use rune::prefs::Prefs;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// (dia, bytes), do mais antigo para o mais novo, um por dia.
type Sizes = BTreeMap<String, Vec<(String, u64)>>;
/// Bytes devolvidos em cada mês.
type Months = BTreeMap<String, u64>;
/// Por item: nome em português e em inglês, bytes devolvidos depois do primeiro dia de limpeza, em quantos dias foi
/// limpo e o último deles.
type Cleaned = BTreeMap<String, (String, String, u64, u32, String)>;
/// O dia da última limpeza confirmada e os itens dela.
type Last = Option<(String, Vec<String>)>;

const KEY: &str = "memoria";
/// À parte: outra forma em `KEY` deixaria ilegível o histórico de quem já usa o Faxina.
const ROOM: &str = "livre";
/// Como começam os nomes dos itens de projeto.
const PROJECTS: [&str; 5] = ["node_modules:", "venv:", "target:", "build-cache:", "rule/"];
/// Variação menor que isto é o dia a dia de um cache, não notícia.
const NOTABLE: u64 = 100 << 20;
/// Um disco que ainda leva mais que isto para encher não é notícia.
const SOON: u64 = 180;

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
    /// Com que versão e pastas protegidas `sizes` foi medido: com outras, o mesmo item é outra conta.
    mark: String,
    months: Months,
    cleaned: Cleaned,
    last: Last,
    /// Espaço livre de cada disco.
    room: Sizes,
    pub trouble: Option<Trouble>,
    /// Um arquivo estragado foi posto de lado, com o nome `memoria.json.bad`, e o histórico recomeçou.
    damaged: bool,
}

/// Quanto um item mudou desde um dia anterior.
#[derive(PartialEq, Eq, Debug)]
pub struct Change<'a> {
    pub grew: bool,
    pub by: u64,
    pub since: &'a str,
}

/// Um disco que vem enchendo e, nesse ritmo, acaba logo.
#[derive(PartialEq, Eq, Debug)]
pub struct Filling<'a> {
    pub letter: &'a str,
    pub since: &'a str,
    /// Livre naquele dia e na última medida.
    pub was: u64,
    pub now: u64,
    /// Até encher.
    pub days: u64,
}

/// Um item que voltou a encher depois de limpo.
#[derive(PartialEq, Eq, Debug)]
pub struct Refill<'a> {
    pub id: &'a str,
    pub pt: &'a str,
    pub en: &'a str,
    /// O que saiu depois do primeiro dia: é isso que voltou a encher.
    pub back: u64,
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
        let saved = store.get::<(Sizes, String, Months, Cleaned, Last)>(KEY);
        // `Prefs` abre vazio o que não consegue ler, e a próxima gravação apagaria o histórico.
        let there = |ext: &str| {
            path.as_ref()
                .is_some_and(|p| p.with_extension(ext).exists())
        };
        let unread = saved.is_none() && there("json");
        let damaged = there("json.bad");
        let (sizes, mark, months, cleaned, last) = saved.unwrap_or_default();
        let room = store.get(ROOM).unwrap_or_default();
        Self {
            room,
            store,
            today,
            sizes,
            mark,
            months,
            cleaned,
            last,
            trouble: unread.then_some(Trouble::Unread),
            damaged,
        }
    }

    /// O histórico vai em uma chave só: ou grava inteiro, ou não grava.
    fn save(&mut self) {
        if self.trouble == Some(Trouble::Unread) {
            return;
        }
        let all = (
            self.sizes.clone(),
            self.mark.clone(),
            self.months.clone(),
            self.cleaned.clone(),
            self.last.clone(),
        );
        let saved = self.store.set(KEY, &all);
        let saved = saved.and_then(|()| self.store.set(ROOM, &self.room));
        if let Err(e) = &saved {
            eprintln!("histórico: {e}");
        }
        self.trouble = saved.is_err().then_some(Trouble::Unsaved);
    }

    // ---- quanto falta para encher ----

    /// Anota o espaço livre de hoje. Quem grava é `saw`, logo depois.
    pub fn measured(&mut self, disks: &[Volume]) {
        let Some(now) = days(&self.today) else { return };
        for v in disks {
            let line = self.room.entry(v.letter.to_string()).or_default();
            line.retain(|(day, _)| *day < self.today && days(day).is_some_and(|d| now - d <= 60));
            line.push((self.today.clone(), v.free));
        }
    }

    /// Precisa de cinco medidas em duas semanas ou mais. Um jogo instalado enche de uma vez e não é ritmo: o espaço tem de
    /// ter caído nas duas metades do período. Sem a medida de hoje não há o que dizer de "agora".
    // shortcut: duas quedas grandes, uma em cada metade, passam por ritmo; olhar a queda por dia se isso incomodar.
    pub fn filling(&self) -> Vec<Filling<'_>> {
        let all = self.room.iter();
        all.filter_map(|(letter, line)| {
            let (since, was) = line.first()?;
            let (last, now) = line.last().filter(|(day, _)| *day == self.today)?;
            let (from, to) = (days(since)?, days(last)?);
            let past_half =
                |(d, _): &&(String, u64)| days(d).is_some_and(|d| (d - from) * 2 >= to - from);
            let (_, half) = line.iter().find(past_half)?;
            let gone = was.checked_sub(*now).filter(|g| *g >= NOTABLE)?;
            let steady = [was.saturating_sub(*half), half.saturating_sub(*now)];
            let known = line.len() >= 5 && to - from >= 14 && steady.iter().all(|d| *d >= gone / 4);
            let left = *now as u128 * (to - from) as u128 / gone as u128;
            Some(Filling {
                letter,
                since,
                was: *was,
                now: *now,
                days: u64::try_from(left).ok().filter(|d| known && *d <= SOON)?,
            })
        })
        .collect()
    }

    // ---- o que cresceu ----

    /// Começa uma análise. Outra pasta protegida ou outra versão mudam o que cada item mede sem que nada tenha
    /// crescido: a comparação recomeça. O prazo só muda o que entra na conta de cada projeto.
    pub fn measuring(&mut self, cfg: &Config) {
        fn sum(v: impl Hash) -> u64 {
            let mut h = DefaultHasher::new();
            v.hash(&mut h);
            h.finish()
        }
        let all = format!("{} {:x} ", env!("CARGO_PKG_VERSION"), sum(&cfg.protected));
        let mark = format!("{all}{:x}", sum((cfg.stale_days, &cfg.limits, &cfg.rules)));
        if self.mark != mark {
            let same = self.mark.starts_with(&all);
            let project = |id: &str| PROJECTS.iter().any(|p| id.starts_with(p));
            self.sizes.retain(|id, _| same && !project(id));
            self.mark = mark;
        }
    }

    /// Guarda os tamanhos de uma análise completa. "Até tanto" é um teto: comparar dois deles inventaria crescimento.
    pub fn saw(&mut self, items: &[Item]) {
        let Some(now) = days(&self.today) else { return };
        for i in items {
            // Uma pasta que não abriu hoje e abre amanhã pareceria crescimento.
            let Size::Exact(bytes) = i.size else { continue };
            if i.unread {
                continue;
            }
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

    /// O tamanho da última análise completa, para a lista já dizer algo enquanto mede de novo. Quem só teve um teto nela
    /// guarda um número mais velho, que não serve.
    pub fn before(&self, id: &str) -> Option<u64> {
        let newest = self.sizes.values().filter_map(|l| l.last()).map(|(d, _)| d);
        let (day, bytes) = self.sizes.get(id)?.last()?;
        (Some(day) == newest.max()).then_some(*bytes)
    }

    pub fn change(&self, i: &Item) -> Option<Change<'_>> {
        let (Size::Exact(now), Some(today)) = (i.size, days(&self.today)) else {
            return None;
        };
        // Faltou somar uma pasta que não abriu: nada diminuiu.
        if i.unread {
            return None;
        }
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
        // O espaço que voltou não é o ritmo do disco: a conta recomeça. O livre oscila sozinho alguns MB.
        self.room.retain(|c, _| {
            !r.disks
                .iter()
                .any(|d| c.starts_with(d.letter) && d.after >= d.before + NOTABLE)
        });
        // O que foi mexido recomeça na próxima análise. Conta também o que saiu sem devolver espaço: com hard links, um
        // node_modules inteiro pode sair assim.
        let mut touched = r.steps.iter().filter(|x| x.removed > 0 || x.freed > 0);
        let project = |id: &str| {
            let mut of = asked.iter().filter(|i| i.group == Group::Projects);
            of.any(|i| i.id == id)
        };
        let ids: Vec<&str> = touched.by_ref().map(|x| x.id.as_str()).collect();
        // Sem o projeto, os pacotes dele ficam sem dono e estes caches "crescem" sem o disco ter crescido.
        let orphans = ids.iter().any(|id| project(id));
        self.sizes.retain(|id, _| {
            let shared = id.starts_with("pnpm") || id.starts_with("uv") || id == "bun";
            !ids.contains(&id.as_str()) && !(orphans && shared)
        });
        let freed: Vec<_> = r.steps.iter().filter(|x| x.freed > 0).collect();
        if freed.is_empty() {
            return self.save();
        }
        let month = self.months.entry(month).or_default();
        for x in freed {
            *month += x.freed;
            // Parou no meio: o resto que sair outro dia ainda é a primeira limpeza, não algo que encheu de novo.
            if x.error.is_some() && !self.cleaned.contains_key(&x.id) {
                continue;
            }
            let e = self.cleaned.entry(x.id.clone()).or_default();
            (e.0, e.1) = (x.name.pt.to_string(), x.name.en.to_string());
            if e.4 != self.today {
                e.3 += 1;
                e.4.clone_from(&self.today);
            }
            if e.3 > 1 {
                e.2 += x.freed;
            }
        }
        self.save();
    }

    /// (mês, bytes devolvidos), do mais novo para o mais antigo.
    pub fn months(&self) -> Vec<(&str, u64)> {
        let all = self.months.iter().rev();
        all.map(|(m, bytes)| (m.as_str(), *bytes)).collect()
    }
    /// Falso assim que o histórico novo tiver o que mostrar: o arquivo posto de lado nunca é apagado.
    pub fn started_over(&self) -> bool {
        self.damaged && self.months.is_empty()
    }

    /// O que foi limpo em dois dias ou mais, do que mais volta a encher para o que menos volta.
    pub fn refills(&self) -> Vec<Refill<'_>> {
        let mut all: Vec<_> = self
            .cleaned
            .iter()
            .filter(|(_, e)| e.3 > 1)
            .map(|(id, (pt, en, back, days, last))| Refill {
                id,
                pt,
                en,
                back: *back,
                days: *days,
                last,
            })
            .collect();
        all.sort_by(|a, b| (b.back, b.days, a.id).cmp(&(a.back, a.days, b.id)));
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

    /// Livre em cada dia de dezembro, em GB.
    fn free(line: &[(u32, u64)]) -> Memory {
        let mut m = memory();
        for (day, gb) in line {
            m.on(&format!("2026-12-{day:02}"));
            m.measured(&[Volume {
                letter: 'C',
                label: String::new(),
                total: 500 << 30,
                free: gb << 30,
                ntfs: true,
            }]);
        }
        m
    }

    #[test]
    fn a_disk_is_filling_only_at_a_steady_pace() {
        let left =
            |line: &[(u32, u64)]| free(line).filling().first().map(|f| (f.days, f.was >> 30));
        assert_eq!(
            left(&[(1, 60), (5, 55), (9, 51), (15, 45), (21, 40)]),
            Some((40, 60))
        );
        // Poucas medidas, ou poucos dias.
        assert_eq!(left(&[(1, 60), (9, 51), (15, 45), (21, 40)]), None);
        assert_eq!(left(&[(1, 60), (3, 55), (5, 51), (7, 45), (9, 40)]), None);
        // Um jogo instalado de uma vez, antes ou depois do meio.
        assert_eq!(left(&[(1, 60), (2, 40), (9, 40), (15, 40), (21, 40)]), None);
        assert_eq!(left(&[(1, 60), (5, 60), (9, 60), (20, 60), (21, 40)]), None);
        // Esvaziando, parado, ou sobrando espaço por muito tempo.
        assert_eq!(left(&[(1, 40), (5, 45), (9, 51), (15, 55), (21, 60)]), None);
        assert_eq!(left(&[(1, 60), (5, 60), (9, 60), (15, 60), (21, 60)]), None);
        assert_eq!(
            left(&[(1, 400), (5, 395), (9, 391), (15, 385), (21, 380)]),
            None
        );
        assert_eq!(
            left(&[(1, 9), (5, 6), (9, 4), (15, 3), (21, 0)]),
            Some((0, 9))
        );
    }

    #[test]
    fn a_cleanup_restarts_the_pace_of_that_disk() {
        let mut m = free(&[(1, 60), (5, 55), (9, 51), (15, 45), (21, 40)]);
        // Uma limpeza que não devolveu nada não muda o ritmo.
        let mut nothing = report(&[]);
        nothing.disks.push(faxina_core::DiskChange {
            letter: 'C',
            before: 40 << 30,
            after: (40 << 30) + 4096,
        });
        m.cleaned(&exact(5), &nothing);
        // Sem a medida de hoje, "agora" seria mentira.
        assert_eq!(m.filling().len(), 1);
        assert_eq!(m.on("2026-12-22").filling().len(), 0);
        m.room.insert("D".into(), vec![("2026-12-21".into(), 1)]);
        let mut r = report(&[("a", 0)]);
        r.disks.push(faxina_core::DiskChange {
            letter: 'C',
            before: 40 << 30,
            after: 50 << 30,
        });
        m.cleaned(&exact(5), &r);
        assert_eq!(
            (m.filling().len(), m.room.into_keys().collect::<Vec<_>>()),
            (0, vec!["D".to_owned()])
        );
    }

    /// O arquivo da 0.7.0 não tem o espaço livre: o histórico dela continua valendo, e o novo se guarda ao lado.
    #[test]
    fn a_history_from_before_is_still_read() {
        let dir =
            std::env::temp_dir().join(format!("faxina-memoria-antiga-{}", std::process::id()));
        _ = std::fs::create_dir_all(&dir);
        let prefs = Prefs::at(dir.join("ajustes.json"));
        let mut old = Prefs::at(dir.join("memoria.json"));
        let sizes = Sizes::from([("a".into(), vec![("2026-12-01".into(), 1000 * MB)])]);
        let months = Months::from([("2026-12".into(), 5)]);
        let all = (sizes, String::new(), months, Cleaned::new(), Last::None);
        old.set(KEY, &all).unwrap();
        drop(old);
        let mut m = Memory::open(&prefs, "2026-12-20".into());
        assert_eq!(
            (m.trouble, m.months(), m.said(1300)),
            (None, vec![("2026-12", 5)], Some((true, 300, "2026-12-01")))
        );
        m.room = free(&[(1, 9)]).room;
        m.saw(&[]);
        drop(m);
        let m = Memory::open(&prefs, "2026-12-20".into());
        assert_eq!((m.trouble, m.months().len(), m.room.len()), (None, 1, 1));
        drop(m);
        _ = std::fs::remove_dir_all(&dir);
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
    fn the_size_shown_while_measuring_is_from_the_last_analysis() {
        let mut m = memory();
        m.on("2026-12-01").saw(&exact(100));
        assert_eq!(m.on("2026-12-20").before("a"), Some(100 * MB));
        // Na última, "a" só teve um teto: 100 MB é de antes dela.
        m.saw(&[item("a", Size::UpTo(900 * MB)), item("b", Size::Exact(MB))]);
        assert_eq!((m.before("a"), m.before("b")), (None, Some(MB)));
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
        let seen = |ids: &[&str]| {
            let mut m = memory();
            let items: Vec<Item> = ids.iter().map(|id| item(id, Size::Exact(9))).collect();
            m.on("2026-12-01").saw(&items);
            m
        };
        let left = |m: &Memory| m.sizes.keys().cloned().collect::<Vec<_>>();
        let mut m = seen(&["a", "b", "pnpm:x", "uv", "bun", "c"]);
        // "b" saiu sem devolver espaço, e "c" nem foi mexido.
        let mut r = report(&[("a", 5), ("b", 0), ("c", 0)]);
        r.steps[1].removed = 40;
        m.cleaned(&exact(5), &r);
        assert_eq!(left(&m), ["bun", "c", "pnpm:x", "uv"]);
        // Limpar um projeto deixa pacotes sem dono: nada cresceu, e estes caches passariam a dizer que sim.
        let mut project = exact(5);
        project[0].group = Group::Projects;
        m.cleaned(&project, &r);
        assert_eq!(left(&m), ["c"]);
    }

    #[test]
    fn another_setting_or_a_half_read_folder_is_not_growth() {
        let mut cfg = Config {
            project_roots: vec![],
            stale_days: 30,
            limits: vec![],
            protected: vec![],
            rules: vec![],
        };
        let mut m = memory();
        m.on("2026-12-01").measuring(&cfg);
        m.saw(&exact(100));
        m.on("2026-12-12").measuring(&cfg);
        assert!(m.said(900).is_some());
        // As pastas de projetos não mudam o que cada item mede.
        cfg.project_roots.push("C:/dev".into());
        m.measuring(&cfg);
        assert!(m.said(900).is_some());
        // O prazo decide que partes de um projeto entram na conta, e só delas.
        let changes: [fn(&mut Config); 3] = [
            |c| c.stale_days = 15,
            |c| c.limits.push(("C:/testes".into(), 15)),
            |c| {
                c.rules.push(faxina_core::Rule {
                    folder: "bin".into(),
                    beside: "*.csproj".into(),
                    days: 90,
                })
            },
        ];
        for change in changes {
            let line = m.sizes["a"].clone();
            m.sizes
                .insert("node_modules:C:/dev/app".into(), line.clone());
            m.sizes.insert("rule/bin/*.csproj:C:/dev/app".into(), line);
            change(&mut cfg);
            m.measuring(&cfg);
            assert!(m.said(900).is_some() && m.sizes.len() == 1);
        }
        // Com uma parte que não abriu hoje, não há o que comparar.
        let mut half = exact(900);
        half[0].unread = true;
        assert_eq!(m.change(&half[0]), None);
        cfg.protected.push("C:/meu".into());
        m.measuring(&cfg);
        assert_eq!(m.said(900), None);
        m.saw(&half);
        assert!(m.sizes.is_empty());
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
        // Só conta o que saiu depois do primeiro dia: os 900 de "c" não voltaram.
        let back = m.refills();
        let back: Vec<_> = back
            .iter()
            .map(|r| (r.id, r.back / MB, r.days, r.last))
            .collect();
        assert_eq!(
            back,
            [("a", 12, 2, "2026-12-02"), ("c", 1, 2, "2027-01-01")]
        );
        // Parou no meio e terminou outro dia: é uma limpeza só, e o mês soma as duas partes.
        let mut half = report(&[("d", 2)]);
        half.steps[0].error = Some(Text::new("parou", "stopped"));
        m.on("2027-01-02").cleaned(&[], &half);
        m.on("2027-01-03").cleaned(&[], &report(&[("d", 8)]));
        assert!(m.refills().iter().all(|r| r.id != "d"));
        assert_eq!(m.months()[0], ("2027-01", 11 * MB));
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
        assert!(!m.started_over());
        // De outra versão, com outro formato.
        let other = r#"{"memoria": 7}"#;
        std::fs::write(&file, other).unwrap();
        let mut m = open();
        assert_eq!(
            (m.trouble, m.started_over()),
            (Some(Trouble::Unread), false)
        );
        m.saw(&exact(1));
        m.confirmed(vec![]);
        m.cleaned(&exact(500), &report(&[("a", 500)]));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
        // Na tela, o que houve desde que o Faxina abriu.
        assert_eq!(m.months().len(), 1);
        // Estragado: vai para o lado e o histórico recomeça.
        std::fs::write(&file, "{ quebrado").unwrap();
        let mut m = open();
        assert_eq!((m.trouble, m.started_over()), (None, true));
        m.saw(&exact(1));
        let aside = std::fs::read_to_string(dir.join("memoria.json.bad")).unwrap();
        assert_eq!(aside, "{ quebrado");
        // O aviso some quando o histórico novo já tem o que mostrar; o arquivo velho fica.
        m.cleaned(&[], &report(&[("a", 1)]));
        assert!(!m.started_over() && !open().started_over());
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
