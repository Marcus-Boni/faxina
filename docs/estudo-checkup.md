# Estudo: o Faxina deve cuidar também de memória e processos?

27/12/2026, sobre a versão 0.7.0. Este é o estudo que veio antes do código. A primeira versão foi construída no mesmo dia, com uma diferença: a espera máxima passou de 15 para cerca de 30 segundos, porque computador ocupado leva mais tempo para abrir os 20 processos.

## Recomendação: fazer em parte

**Fazer** um check-up só de leitura, que responde a uma pergunta: *os programas que fecham estão saindo mesmo da memória?* Quando a resposta é não, a memória some sem que o Gerenciador de Tarefas aponte um culpado. A pessoa não tem como descobrir sozinha, e o teste é rápido e objetivo.

**Não fazer** "acelerar o PC": liberar RAM, encerrar programas, caçar sobras ou gerenciar o que abre com o Windows. Nisso o Windows já ajuda, o ganho é pequeno ou há risco de perder trabalho.

**Deixar para depois**, só se o check-up for usado: memória agrupada pelo programa que abriu os outros.

O argumento contra também é forte: o problema parece raro, e a maioria verá "nada encontrado". Vale a pena porque a primeira versão é pequena e porque quase ninguém instalaria um aplicativo só para isso.

## Para quem e com que frequência

Não achamos dado de quantos computadores têm o problema. Achamos casos independentes, em marcas diferentes:

| Caso | O que houve | Causa |
| --- | --- | --- |
| [Notebook AMD, 2024](https://community.frame.work/t/memory-leak-on-windows-11-caused-by-zombie-processes/49848) | Outra pessoa, no mesmo tópico, relata 32 GB cheios em cerca de dois dias | Suspeita: driver de vídeo. Outra versão melhorou |
| [Outro notebook AMD, 2024 e 2025](https://community.frame.work/t/windows-driver-memory-leak/59547) | A etiqueta `Proc` crescia por dias, até o sistema parar de responder | Suspeita: driver de vídeo. Melhorou com um mais novo |
| [Computador de mesa com Intel Arc, 2025](https://community.intel.com/t5/Intel-ARC-Graphics/Resource-leak/m-p/1656817) | Processos terminados continuavam listados | Suspeita: driver de vídeo. Parou ao removê-lo |
| [Computador de trabalho, 2018](https://randomascii.wordpress.com/2018/02/11/zombie-processes-are-eating-your-memory/) | 506 mil processos presos e 32 GB devolvidos ao fechar o culpado | Confirmada: programa de gestão da empresa |

Há ainda um [defeito parecido, de 2026](https://community.frame.work/t/ryzen-ai-300-on-windows-amd-display-driver-amdkmdag-sys-leaks-non-paged-pool-at-every-program-start/85521), com relatos em pelo menos três marcas. O driver perde memória a cada programa aberto, mas em outro tipo de registro. **O teste proposto não garante pegar esse caso.**

A demanda pelo Faxina também não está provada: em 27/12/2026 o repositório tinha dois dias, nenhuma issue e poucas dezenas de downloads.

| Público | Problema real | O Windows já resolve? | Decisão |
| --- | --- | --- | --- |
| Quem programa | Abre milhares de processos curtos, o que acelera o defeito | Não | Check-up |
| Estudo e escritório | "Desligo todo dia e continua lento": com a inicialização rápida, desligar [guarda o núcleo do Windows](https://learn.microsoft.com/en-us/windows/win32/power/system-power-states) em vez de recomeçar | Em parte: Reiniciar recomeça do zero, mas a tela não explica a diferença | Uma linha no check-up |
| Suporte à família | Saber se é defeito ou só programa demais aberto | Em parte | O resultado cabe em uma captura de tela |
| Quem joga | Programas em segundo plano | Sim, pelo Gerenciador de Tarefas | Fora |
| Todos | Programas que abrem com o Windows | Sim, [com o impacto de cada um](https://support.microsoft.com/en-us/windows/configure-startup-applications-in-windows-115a420a-0bff-4a6f-90e0-1934c844e473) | Fora |

## As ideias comparadas

| Ideia | Utilidade | Esforço | Risco | Público | Parecer |
| --- | --- | --- | --- | --- | --- |
| 1. Check-up com teste ativo | Alta para poucos | Médio | Baixo | Todos | **Fazer**, sem a lista de suspeitos |
| 2. Memória por origem | Média | Médio | Baixo | Quem programa | Depois |
| 3. Fechar e tentar de novo | Baixa: metade já existe | Alto | Alto | Quem programa | Não fechar |
| 4. Sobras | Baixa: 177 MB medidos | Médio | Alto | Quem programa | Não fazer |
| 5. Antes e depois no Histórico | Baixa sem uso repetido | Baixo | Baixo | Todos | Depois |
| Nova: tempo sem reiniciar | Média | Baixo | Baixo | Todos | **Junto com a 1** |

**Por que tirar a lista de suspeitos.** Dois serviços do fabricante somavam 512 mil referências a processos, mas só existiam 2.114 objetos de processo, e o teste ativo passou. O número de referências não separa culpado de inocente. O FindZombieHandles acha o culpado copiando as referências de cada programa. Sem administrador, isso não alcança os serviços, e em nenhum caso alcança os drivers, que são os principais suspeitos.

**Por que a ideia 3 quase não sobra.** O relatório já mostra quem está com o arquivo aberto e já tem o botão "Tentar de novo o que faltou". Ele volta à simulação só com esses itens (`retry` em [state.rs](../crates/app/src/state.rs)). Faltaria fechar o programa, que é justamente a parte perigosa: [`TerminateProcess`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess) não dá ao programa chance de salvar.

**Um ganho medido na ideia 2.** Por nome, o maior grupo tinha 24 processos. Por origem, o mesmo programa respondia por 181. É informação boa para quem programa, mas não resolve nada sozinha.

## O que as ferramentas parecidas fazem

| Ferramenta | O que faz | O que falta para este caso |
| --- | --- | --- |
| [Gerenciador de Tarefas](https://support.microsoft.com/en-us/windows/tips-to-improve-pc-performance-in-windows-b3b3ef5b-5953-fb6a-2528-4bbed82fba96) | Uso de memória, fechar programas, inicialização | [Não lista processos presos](https://scorpiosoftware.net/2022/05/14/zombie-processes/) |
| [Process Explorer](https://learn.microsoft.com/en-us/sysinternals/downloads/process-explorer) | Referências abertas por processo | Também não lista os presos; exige saber o que procurar |
| [RAMMap](https://learn.microsoft.com/en-us/sysinternals/downloads/rammap) | Análise detalhada da memória física | Mostra números, não um diagnóstico |
| [PoolMon](https://learn.microsoft.com/en-us/windows-hardware/drivers/debugger/using-poolmon-to-find-a-kernel-mode-memory-leak) | Memória do núcleo por etiqueta | Vem no kit de quem escreve drivers |
| [FindZombieHandles](https://github.com/randomascii/blogstuff/tree/main/FindZombieHandles) | Lista presos e quem os segura | Linha de comando; incompleto sem administrador; não examina drivers |
| [PC Manager](https://pcmanager.microsoft.com/en-us) | Limpeza, "Boost" e verificação de saúde | O site não cita este problema |
| [BleachBit](https://www.bleachbit.org/features) | Limpeza de disco e privacidade | Não trata de processos |

O Faxina seria melhor em um ponto só: dizer em português simples se o defeito existe e o que fazer.

## Primeira versão

### Tela

Uma tela "Check-up" depois de Histórico. Ajustes passa a Ctrl+5. Nada roda ao abrir a tela, só ao clicar.

> **Os programas que fecham estão saindo da memória?**
> O Faxina abre e fecha 20 processos pequenos dele mesmo e confere se o Windows os liberou. Leva alguns segundos. Nenhum programa seu é fechado.
> **[Fazer check-up]**

| Resultado | Quando | Texto |
| --- | --- | --- |
| Tudo certo | Os 20 sumiram | "Os 20 processos saíram da memória. Este teste não encontrou o problema. Ele não explica outras causas de lentidão." |
| Problema | 10 ou mais ficaram por 10 segundos | "18 de 20 processos terminaram e continuam na memória. Isso se acumula até o computador ficar lento." E os passos abaixo |
| Não conclusivo | De 1 a 9 ficaram por 10 segundos | "3 de 20 ainda não saíram. Pode ser passageiro, como o antivírus conferindo. Repita em alguns minutos." |
| Não deu | Não abriu os 20 ou o Windows não respondeu | "Não deu para testar agora." Sem número e sem conclusão |

Passos quando há problema:

1. "Salve seu trabalho e use **Reiniciar**, não Desligar. Isso devolve a memória."
2. "Repita o check-up. Se voltar, atualize o driver de vídeo pelo site do fabricante. É a causa mais comum nos relatos que encontramos, mas não é certeza." Mostra nome e data do driver de cada placa de vídeo (muitos notebooks têm duas), sem dizer se há outro mais novo.
3. "Se continuar, mostre esta tela para quem cuida do seu computador."

Abaixo, em "Detalhes", sem cor de alerta:

- "Processos terminados que o Windows ainda guarda: 1.564, cerca de 100 MB (estimativa)."
- "Memória do Windows e dos drivers: 3,4 GB."
- "Sem reiniciar há 1 dia e 8 horas. Desligar pode não contar como reiniciar."

Se a estimativa passar de 1 GB com o teste aprovado, a tela diz: "Há processos acumulados desde a última reinicialização. Reiniciar devolve essa memória."

### Como evitar alarme falso

- **O veredito vem só do teste ativo**, sobre processos que o próprio Faxina abriu. O total do computador oscila sozinho (variou 56 para baixo durante um teste) e nunca gera alerta de defeito.
- **Não existe "normal" conhecido** para o total, então a tela mostra o custo estimado em memória, não um julgamento.
- **Tempo para assentar:** a primeira conferência é aos 100 ms, porque logo ao terminar é comum um processo ainda aparecer. Se algum ficar, confere de novo até 10 segundos. Só então dá o resultado.
- **Identidade conferida:** número do processo e hora de início, como `chain` já faz, porque o Windows reaproveita números.
- **Sem tom alarmante.** A Microsoft classifica como indesejado o programa que [exagera sobre a saúde do computador](https://learn.microsoft.com/en-us/unified-secops/criteria). É mais um motivo para não prometer velocidade.

### Onde fica o código

| Lugar | O que entra |
| --- | --- |
| `crates/disk/src/checkup.rs` (novo) | Abrir os processos, conferir se sumiram, total de objetos, driver e tempo ligado. É onde já estão as chamadas ao Windows e a leitura de processos |
| `crates/core/src/checkup.rs` (novo) | A regra que transforma números em resultado. Função pura, sem Windows |
| `crates/app/src/ui/checkup.rs` (novo) | A tela |
| `main.rs`, `state.rs`, `ui/mod.rs`, `ui/palette.rs`, `scenes.rs` | Saída imediata do processo de teste, estado, `Screen`, atalhos (hoje `'1'..='4'`) e cenas |
| `PRODUCT.md`, `CONTRIBUTING.md`, os dois `README` e `CHANGELOG.md` | Propósito, lugar do código, uso e novidade |

Crate novo não se justifica para dois arquivos pequenos. O nome `memory.rs` fica com o que já é: o que o Faxina lembra entre usos.

Pelo tamanho de uma tela parecida (`history.rs`, 296 linhas), a estimativa é de 500 a 700 linhas com testes. O ajudante com administrador não muda.

### Testes

- **A regra:** tabela de casos (0, 1, 9, 10 e 20 presos; menos de 20 abertos; leitura ausente).
- **O defeito, de verdade e sem estragar nada:** o teste abre processos dele mesmo e **segura a referência** de propósito. Eles precisam aparecer como presos e sumir quando soltos. O protótipo já fez isso.
- **Número reaproveitado:** hora de início diferente conta como "sumiu".
- **Tela:** uma cena para cada resultado, nos dois idiomas e temas, com teclado e nomes acessíveis.
- Nenhum teste encerra processo, nem depende do total de objetos da máquina.

### Critérios de aceite

1. Sem administrador, o resultado sai em até 5 segundos em máquina saudável e livre, e cerca de 30 no pior caso. A janela não trava.
2. Com as referências seguradas, acusa 20 de 20. Soltas, 0 de 20.
3. Se a leitura não documentada falhar, a linha some de "Detalhes" e o teste continua valendo.
4. O código não chama `TerminateProcess`, `RmShutdown` nem `EmptyWorkingSet`.
5. O check-up fica indisponível durante uma limpeza.
6. O executável novo passa pelo Defender, inclusive baixado da internet, e o teste é repetido nesse estado.
7. Antes de publicar, roda em pelo menos três outros computadores, sem alarme falso.

### Fora da primeira versão

> Atualização de 27/12/2026: a memória por origem e os programas da inicialização entraram depois, só para mostrar. Quem fecha ou desliga é a pessoa, na tela do próprio Windows. O resto da lista continua de fora.

Lista de suspeitos, memória por origem, registro no Histórico, linha de comando, encerrar programas, liberar RAM, programas da inicialização, aviso automático.

## O que foi comprovado

Protótipo descartável em Rust, fora do repositório, com `windows-sys` 0.61.2, sem administrador, em um notebook com Windows 11 e 32 GB, ligado havia 32 horas.

| Fato | Como |
| --- | --- |
| Numa máquina saudável, nenhum processo fica preso | `teste 20 0` (três vezes), `teste 40 0` e `teste 120 0`: 220 processos, todos sumidos na leitura de 100 ms |
| O teste acusa quando há processo preso | `teste 40 1`, que segura as referências: 40 de 40 presos por 10 segundos, 0 depois de soltar |
| 20 processos abrem em cerca de 0,7 s | `teste 20 0`: de 0,59 a 0,68 s. A rodada de 120 levou 36 s, sem causa identificada: é preciso limite de tempo |
| O total de objetos sai de uma leitura mais simples que a do diagnóstico original | `read`: `NtQueryObject`, classe 3, deu o mesmo valor da etiqueta `Proc` (2.114) em cerca de 0,1 ms |
| Havia cerca de 1.560 processos terminados ainda guardados, com o teste aprovado | `pids`: pergunta por cada número de processo. Achou 1.561, e a conta de objetos menos vivos dá quase o mesmo |
| Ler todas as referências é possível, mas caro para o que informa | `read`: `NtQuerySystemInformation`, classe 64, 1,3 milhão de itens, 56 MB, 0,2 s |
| Agrupar por origem é rápido | `arvore`: classe 5, 12 ms para cerca de 540 processos |
| Driver de vídeo, tempo ligado e memória do núcleo são legíveis | `driver` (registro do Windows), `ligado` (`GetTickCount64`) e `perf` (`GetPerformanceInfo`) |
| O Defender não acusou o protótipo | `MpCmdRun -Scan -ScanType 3 -File checkup.exe`, com a proteção em tempo real ligada |

Os nomes em `código` à direita são os comandos do protótipo. O centro do teste ativo, que usa só funções documentadas:

```rust
// Abre, espera terminar, guarda número e hora de início, e solta a referência.
let mut c = Command::new(exe).arg("noop").creation_flags(CREATE_NO_WINDOW).spawn()?;
let quem = (c.id(), inicio(c.as_raw_handle())); // GetProcessTimes
c.wait()?;
drop(c);
// Depois: preso = ainda abre, é o mesmo processo e já tem hora de fim.
let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, quem.0);
let preso = !h.is_null() && inicio(h) == quem.1 && fim(h) != 0;
```

**Custo em Rust.** O teste usa o que `crates/disk` já importa. "Detalhes" pede três partes a mais do `windows-sys`: `Win32_System_ProcessStatus`, `Win32_System_SystemInformation` e `Win32_System_WindowsProgramming`. A `windows-sys` tem a função `NtQueryObject`, mas não o nome da classe 3, e chama de reservado o campo com o total. O número da classe e a posição do campo ficariam escritos à mão: é essa a parte que uma versão nova do Windows pode quebrar.

**Garantias da Microsoft.** A classe 3 de `NtQueryObject` e as classes 22 e 64 não aparecem na documentação ([`NtQueryObject`](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryobject), [`NtQuerySystemInformation`](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntquerysysteminformation)), e as duas funções podem mudar sem aviso. Por isso a proposta usa só a classe 3, só em "Detalhes". A memória do Windows e dos drivers vem de [`GetPerformanceInfo`](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-performance_information), documentada. A página de `OpenProcess` não descreve o caso de processo terminado: esse comportamento foi medido.

## O que ainda é suposição

- **Que o teste pega o defeito de driver real.** Este notebook já foi corrigido. O protótipo provou o caso da referência segurada por programa, não por driver. O diagnóstico original (120 de 120 presos antes, nenhum depois) usou outra medida, o total de objetos.
- **64 KB por processo preso.** A conta bate em dois casos (262 mil para 16 GB neste notebook, 506 mil para 32 GB no caso de 2018), mas pode variar.
- **Os limites de 10 em 20 e de 1 GB.** São escolhas prudentes, ainda sem outras máquinas para calibrar.
- **Que desligar com a inicialização rápida mantém os processos presos.** Decorre da documentação, mas não foi testado.
- **O tempo com o `faxina.exe` de verdade.** O protótipo é bem menor.
- **O risco com antivírus.** Abrir 20 cópias de si mesmo pode chamar atenção em um programa sem assinatura. Consultar processos não é novidade: `programs()`, em [lock.rs](../crates/disk/src/lock.rs), já faz isso. Encerrar programas de terceiros seria um passo a mais, e fica fora.

## Decisões do dono do projeto

1. **Reabrir o escopo?** Em 26/12/2026, "acelerar o PC" ficou fora. Palpite: continua fora. Entra só o diagnóstico, que não promete velocidade.
2. **Faxina ou outro aplicativo?** Palpite: Faxina, como tela secundária. A abertura continua sendo a limpeza de disco. O custo é uma promessa menos direta; se a tela crescer além desta pergunta, vale separar.
3. **Mudar o propósito em `PRODUCT.md`?** Palpite: manter o disco como centro e os desenvolvedores como público principal, com estes acréscimos:
   - Em *Purpose*: "Também verifica, quando a pessoa pede, se os programas fechados estão saindo da memória, um problema que o Gerenciador de Tarefas não mostra."
   - Em *Principles*: "**Diagnóstico não é promessa.** O check-up só lê, diz o que não sabe e não oferece 'acelerar' nem 'liberar RAM'."
4. **O Faxina pode encerrar programas algum dia?** Palpite: não. Continua dizendo quem está com o arquivo aberto, e a pessoa fecha.
5. **Testar em outros computadores antes de construir?** Palpite: construir primeiro e exigir três máquinas antes de publicar. Se aparecer uma com o defeito ativo, ela vale mais que as outras.
6. **Quando publicar?** Palpite: depois que a [0.3.0 for aceita no winget](https://github.com/microsoft/winget-pkgs/pull/518153). A validação automática já passou, e o pedido ainda está aberto. Assim, um alarme de antivírus na versão nova não se mistura com essa análise.
