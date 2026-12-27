# Revisão do Faxina para Windows

O fluxo de limpeza exige simulação e confirmação. Esta revisão cobre a resposta da janela, a confiabilidade dos registros e a validação do pacote antes da publicação.

## Atualizações implementadas

Ao abrir a janela, o Faxina consulta a [última publicação estável do GitHub](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) fora da thread da interface. Compara os três números da versão com os do executável. Uma versão superior ganha um link na lateral. O foco e a ação principal da tela continuam onde estavam. A consulta pode ser desativada em Ajustes, seguindo o exemplo das [preferências do BleachBit](https://docs.bleachbit.org/doc/preferences/).

Na simulação com a versão instalada 0.5.0, a consulta real trouxe a [v0.6.0](https://github.com/Marcus-Boni/faxina/releases/tag/v0.6.0). O teste da interface registrou o endereço solicitado pelo clique e o comparou com o campo `html_url` da publicação. A abertura desse endereço no navegador confirmou o título da versão. O [teste sem rede](../crates/app/src/tests.rs) também verifica foco, clique e Enter nos dois temas. A cena `atualizacao` permite repetir o cenário mesmo quando o GitHub publicar outra versão.

## Melhorias implementadas

### 1. Avisar quando o registro da limpeza ficar incompleto

Se a [gravação](../crates/app/src/record.rs) falhar no início, o [relatório](../crates/app/src/ui/flow.rs) mostra “Registro não salvo” e oculta “Abrir registro”. Se falhar depois de guardar o plano, mostra “Registro incompleto” e mantém o arquivo acessível. A limpeza continua e os resultados por item ficam disponíveis na tela.

**Como validar** — Os testes simulam um caminho inválido e falhas de escrita durante uma etapa e no encerramento. As cenas `relatorio-sem-registro` e `relatorio-incompleto` permitem conferir os avisos sem apagar arquivos.

### 2. Evitar que uma unidade lenta trave a janela

[A enumeração](../crates/core/src/engine.rs) descarta unidades de rede e volumes inacessíveis antes de consultar o espaço. [A janela](../crates/app/src/state.rs) solicita os dados em segundo plano, como faz o [WinDirStat com a varredura](https://github.com/windirstat/windirstat/blob/master/windirstat/WinDirStatModel.h). A limpeza mede os discos antes e depois de apagar. O relatório usa os valores daquela operação, mesmo após uma visita a Explorar.

**Como validar** — Um teste exclui uma unidade de rede simulada antes da medição. Outro bloqueia a resposta de um disco, navega pelo teclado até Ajustes e confere que a resposta atrasada não substitui as medições de uma nova operação.

### 3. Testar o ZIP que será publicado

[O fluxo de publicação](../.github/workflows/release.yml) testa o ZIP antes de atestar sua procedência e criar o rascunho, seguindo o exemplo do [VS Code](https://github.com/microsoft/vscode/blob/main/test/smoke/README.md). [O teste](../scripts/test-release-zip.ps1) extrai o pacote em uma pasta temporária, confere os arquivos obrigatórios e compara `--version` com a tag. Depois executa `check-ui` em português e inglês com preferências isoladas. A cada abertura, o programa monta a tela em memória e devolve o texto do botão de simulação se ele estiver habilitado e tiver tamanho visível. O teste confere o texto e verifica se o arquivo de ajustes permaneceu intacto. Qualquer falha impede a publicação.

**Como validar** — Em PowerShell, execute `./scripts/test-release-zip.ps1 -Archive ./faxina-vX.Y.Z-windows-x64.zip -Tag vX.Y.Z`, substituindo `X.Y.Z` pela versão do pacote em teste. A cena usa dados fictícios e dispensa GPU. A limpeza real continua em uma tarefa separada, na máquina descartável.

## Para uma etapa futura

### Assinar o executável

Avaliar Authenticode, [como no BleachBit](https://www.bleachbit.org/download), para permitir que o Windows identifique o publicador.

### Testar o fluxo com leitor de tela no Windows

[Os testes de interface](../crates/app/src/tests.rs) já verificam foco, nomes acessíveis e espaço disponível. Também vale ouvir os anúncios reais, especialmente quando a análise e a consulta de versão terminam quase juntas.

Adotar um roteiro curto com teclado, alto contraste e NVDA, seguindo o [roteiro do VS Code](https://github.com/microsoft/vscode/wiki/Screen-Reader-Test).

**Como validar** — Com dados de teste, navegar da análise à confirmação, cancelar com Esc e conferir o retorno do foco. Verificar se o aviso de versão é anunciado sem interromper a tarefa. Em máquina descartável, concluir a limpeza e conferir a leitura do resultado e dos itens que falharam.
