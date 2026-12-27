//! O que os números do check-up querem dizer. A conclusão sai só do teste com os processos do próprio Faxina.
use faxina_disk::checkup::{self, COUNT, Graphics, Machine};

/// Quanto cada processo preso costuma ocupar. Estimativa: bateu em dois computadores, mas pode variar.
const EACH: u64 = 64 << 10;
/// A partir daqui vale dizer que reiniciar devolve a memória.
const A_LOT: u64 = 1 << 30;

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

#[derive(Clone, Debug)]
pub struct Checkup {
    /// Quantos dos `COUNT` ficaram; `None` = não deu para testar.
    pub stuck: Option<usize>,
    pub machine: Machine,
    pub graphics: Vec<Graphics>,
}

impl Checkup {
    pub fn run() -> Self {
        Self {
            stuck: checkup::stuck().ok(),
            machine: checkup::machine(),
            graphics: checkup::graphics(),
        }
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
            graphics: vec![],
        }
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
