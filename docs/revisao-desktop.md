# Revisão do Faxina para Windows

O fluxo de limpeza já exige simulação e confirmação. A prioridade é garantir que a janela continue respondendo, que o resultado seja confiável mesmo com o disco cheio e que o pacote entregue tenha passado pelo mesmo fluxo. As propostas abaixo vêm da leitura do código e dos testes. As falhas de disco e de rede descritas são riscos a reproduzir.

## Atualizações implementadas

Ao abrir a janela, o Faxina consulta a [última publicação estável do GitHub](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) fora da thread da interface. Compara os três números da versão com os do executável. Uma versão superior ganha um link na lateral. O foco e a ação principal da tela continuam onde estavam. A consulta pode ser desativada em Ajustes, seguindo o exemplo das [preferências do BleachBit](https://docs.bleachbit.org/doc/preferences/).

Na simulação com a versão instalada 0.5.0, a consulta real trouxe a [v0.6.0](https://github.com/Marcus-Boni/faxina/releases/tag/v0.6.0). O teste da interface registrou o endereço solicitado pelo clique e o comparou com o campo `html_url` da publicação. A abertura desse endereço no navegador confirmou o título da versão. O [teste sem rede](../crates/app/src/tests.rs) também verifica foco, clique e Enter nos dois temas. A cena `atualizacao` permite repetir o cenário mesmo quando o GitHub publicar outra versão.

## Melhorias propostas por prioridade

### 1. Avisar quando o registro da limpeza ficar incompleto

[A gravação](../crates/app/src/state.rs) descarta os erros de criação, de cada etapa e de encerramento do registro. [O relatório](../crates/app/src/ui/flow.rs) decide se mostra “Abrir registro” pela presença do caminho. Com pouco espaço, a pessoa pode perder o histórico detalhado ou abrir um arquivo parcial sem perceber.

Manter a limpeza disponível. Distinguir no relatório “Registro não salvo” de “Registro incompleto” e preservar os resultados por item. O [GitHub Desktop](https://github.com/desktop/desktop/blob/development/docs/installation.md#log-files) também usa registros locais para diagnóstico. Aqui, o ponto crítico é informar quando esses dados faltam.

**Como validar** — Simular falhas na criação, no meio e no fechamento do arquivo. Conferir a mensagem, os itens concluídos e a disponibilidade do botão em cada caso.

### 2. Evitar que uma unidade lenta trave a janela

[A enumeração](../crates/core/src/engine.rs) verifica se a unidade é fixa, mas consulta o espaço antes de descartar as demais. [A janela](../crates/app/src/state.rs) chama essa rotina ao analisar, iniciar e concluir a limpeza. Uma unidade de rede indisponível pode atrasar até a exibição do resultado.

Descartar unidades inelegíveis antes da medição e mover as consultas restantes para fora da thread da janela, como faz o [WinDirStat com a varredura](https://github.com/windirstat/windirstat/blob/master/windirstat/WinDirStatModel.h). Preservar a ordem das medições antes e depois da limpeza.

**Como validar** — Simular uma unidade de rede desconectada e um disco fixo lento. Verificar que a primeira não é medida, que o teclado continua respondendo e que o relatório usa as medições da operação correta.

### 3. Testar o ZIP que será publicado

[O fluxo de publicação](../.github/workflows/release.yml) já testa a limpeza em máquina descartável, gera o ZIP e atesta sua procedência. Falta executar o programa extraído desse ZIP. Uma dependência ausente ou um arquivo empacotado incorretamente pode passar pelos testes do código.

Seguir a prática do [VS Code de testar a compilação distribuível](https://github.com/microsoft/vscode/blob/main/test/smoke/README.md). Antes de criar o rascunho da publicação, extrair o ZIP em Windows limpo, conferir `--version`, renderizar uma cena e reabrir com preferências de teste. Avaliar também a assinatura do executável com Authenticode, [como no BleachBit](https://www.bleachbit.org/download), para que o Windows possa identificar o publicador.

**Como validar** — Bloquear a publicação se a versão divergir da tag, a cena falhar ou os ajustes se perderem. Se houver assinatura, verificar o publicador no executável extraído.

### 4. Testar o fluxo com leitor de tela no Windows

[Os testes de interface](../crates/app/src/tests.rs) já verificam foco, nomes acessíveis e espaço disponível. Também vale ouvir os anúncios reais, especialmente quando a análise e a consulta de versão terminam quase juntas.

Adotar um roteiro curto com teclado, alto contraste e NVDA, seguindo o [roteiro do VS Code](https://github.com/microsoft/vscode/wiki/Screen-Reader-Test).

**Como validar** — Com dados de teste, navegar da análise à confirmação, cancelar com Esc e conferir o retorno do foco. Verificar se o aviso de versão é anunciado sem interromper a tarefa. Em máquina descartável, concluir a limpeza e conferir a leitura do resultado e dos itens que falharam.
