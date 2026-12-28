//! O que os números do check-up querem dizer. A conclusão sai só do teste com os processos do próprio Faxina.
use faxina_disk::checkup::{self, COUNT, Graphics, Machine};
use faxina_disk::memory::{self, Using};
use faxina_disk::startup::{self, Opens};

/// Quanto cada processo preso costuma ocupar. Estimativa: bateu em dois computadores, mas pode variar.
const EACH: u64 = 64 << 10;
/// A partir daqui vale dizer que reiniciar devolve a memória.
const A_LOT: u64 = 1 << 30;
/// Quantos programas a tela mostra: depois destes, fechar um quase não devolve memória.
pub const TOP: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Todos saíram da memória.
    Fine,
    /// Alguns ficaram: pode ser só o antivírus conferindo.
    Unclear,
    /// Metade ou mais ficou.
    Stuck,
    /// O teste não chegou ao fim: nada a concluir.
    Untested,
}

#[derive(Clone, Default, Debug)]
pub struct Checkup {
    /// Quantos dos `COUNT` ficaram; `None` = não deu para testar.
    pub stuck: Option<usize>,
    pub machine: Machine,
    pub graphics: Vec<Graphics>,
    /// (total, livre).
    pub ram: Option<(u64, u64)>,
    /// Do que mais usa a memória para o que menos usa.
    pub using: Vec<Using>,
    /// O que abre com o Windows, do que mais usa a memória para o que menos usa.
    pub startup: Vec<Opens>,
}

impl Checkup {
    pub fn run() -> Self {
        let mut all = Self {
            stuck: checkup::stuck().ok(),
            machine: checkup::machine(),
            graphics: checkup::graphics(),
            ram: memory::ram(),
            using: memory::using(TOP),
            startup: startup::at_startup(),
        };
        all.by_memory();
        all
    }
    fn by_memory(&mut self) {
        let mut startup = std::mem::take(&mut self.startup);
        startup.sort_by_key(|o| std::cmp::Reverse(self.uses(o)));
        self.startup = startup;
    }
    /// Quanto usa agora um programa que abre com o Windows; `None` = não está aberto, ou não dá para saber qual é.
    pub fn uses(&self, o: &Opens) -> Option<u64> {
        let mut all = self.using.iter();
        let it = all.find(|u| !u.exe.is_empty() && u.exe.eq_ignore_ascii_case(&o.exe))?;
        Some(it.bytes)
    }
    pub fn verdict(&self) -> Verdict {
        match self.stuck {
            None => Verdict::Untested,
            Some(0) => Verdict::Fine,
            Some(n) if n * 2 < COUNT => Verdict::Unclear,
            Some(_) => Verdict::Stuck,
        }
    }
    /// Quanto os processos acabados que o Windows guarda ocupam, por alto.
    pub fn kept_bytes(&self) -> Option<u64> {
        Some(self.machine.kept? * EACH)
    }
    /// O teste passou, mas há muito acumulado desde a última vez que o Windows começou do zero.
    pub fn piled_up(&self) -> bool {
        self.verdict() == Verdict::Fine && self.kept_bytes().is_some_and(|b| b > A_LOT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn with(stuck: Option<usize>, kept: Option<u64>) -> Checkup {
        Checkup {
            stuck,
            machine: Machine {
                kept,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    #[test]
    fn startup_programs_come_with_what_they_use_now() {
        let using = |exe: &str, bytes| Using {
            name: exe.into(),
            exe: exe.into(),
            bytes,
            processes: 1,
            with: vec![],
        };
        let opens = |exe: &str| Opens {
            name: exe.into(),
            exe: exe.into(),
        };
        let mut c = Checkup {
            using: vec![using("", 900), using("Grande", 500), using("leve", 20)],
            startup: vec![opens(""), opens("Fechado"), opens("Leve"), opens("grande")],
            ..Default::default()
        };
        c.by_memory();
        let got: Vec<_> = c.startup.iter().map(|o| (&*o.exe, c.uses(o))).collect();
        assert_eq!(
            got,
            [
                ("grande", Some(500)),
                ("Leve", Some(20)),
                ("", None),
                ("Fechado", None)
            ]
        );
    }
    #[test]
    fn the_verdict_comes_from_our_own_processes_only() {
        for (stuck, verdict) in [
            (None, Verdict::Untested),
            (Some(0), Verdict::Fine),
            (Some(1), Verdict::Unclear),
            (Some(9), Verdict::Unclear),
            (Some(10), Verdict::Stuck),
            (Some(20), Verdict::Stuck),
        ] {
            // O total do computador, por maior que seja, não muda a conclusão.
            for kept in [None, Some(0), Some(500_000)] {
                assert_eq!(with(stuck, kept).verdict(), verdict, "{stuck:?} {kept:?}");
            }
        }
    }
    #[test]
    fn a_pile_is_mentioned_only_when_the_test_passed() {
        assert!(with(Some(0), Some(20_000)).piled_up());
        assert!(!with(Some(0), Some(1_564)).piled_up());
        assert!(!with(Some(0), None).piled_up());
        assert!(!with(Some(20), Some(20_000)).piled_up() && !with(None, Some(20_000)).piled_up());
        assert_eq!(with(None, Some(1_600)).kept_bytes(), Some(100 << 20));
    }
}
