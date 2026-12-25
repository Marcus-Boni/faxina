use crate::model::*;

/// Discos fixos, o do sistema primeiro.
pub fn volumes() -> Vec<Volume> { vec![] }
/// Procura e mede tudo que pode ser limpo. Só lê. Bloqueia; rode fora da thread da tela.
pub fn analyze(_cfg: &Config, _cancel: &Cancel, _emit: &(dyn Fn(AnalyzeEvent) + Sync)) {}
/// Refaz as contas dos itens escolhidos e lista exatamente o que será feito, na ordem certa. Só lê.
pub fn simulate(_cfg: &Config, _items: &[Item], _cancel: &Cancel) -> Plan { Plan { steps: vec![], estimate: 0 } }
/// Executa o plano. Cada alvo é conferido de novo no instante de apagar.
pub fn clean(_cfg: &Config, _plan: Plan, _cancel: &Cancel, _emit: &(dyn Fn(CleanEvent) + Sync)) -> Report { Report::default() }
