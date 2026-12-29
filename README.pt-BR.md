<img src="crates/app/assets/icon.png" width="72" alt="">

# Faxina

Limpador de disco para quem programa no Windows. Encontra os caches que as ferramentas de desenvolvimento deixam para trás, mostra o que cada um custa para refazer e apaga só o que você confirmar.

[English](README.md)

## Baixar

Baixe o `faxina-vX.Y.Z-windows-x64-setup.exe` em [Releases](https://github.com/Marcus-Boni/faxina/releases) e abra. Não precisa de administrador. Para usar sem instalar, baixe o zip, extraia e abra o `faxina.exe`. A versão 0.10.0 e as anteriores só têm o zip. O programa não tem assinatura digital, então o Windows pode mostrar um aviso do SmartScreen na primeira vez. Para conferir que o arquivo veio deste repositório:

```powershell
gh attestation verify faxina-v0.11.0-windows-x64-setup.exe --repo Marcus-Boni/faxina
```

Para remover, desinstale o Faxina nas Configurações do Windows ou, se usou o zip, apague a pasta extraída. Depois, apague a `%APPDATA%\dev.faxina.app`, onde ficam os ajustes, os registros das limpezas e o histórico. O cache gráfico em `%LOCALAPPDATA%\rune\pipeline-cache` é pequeno e dividido com outros programas feitos em Rune.

![Tela de limpeza no tema escuro](docs/limpeza-dark.png)

## O que ele faz

- **Limpeza:** procura caches de npm, pnpm, uv, cargo, NuGet, Gradle, Electron, Cypress, navegadores, editores, agentes de código e aplicativos como Notion, Discord e Teams, além de `node_modules`, `target` e ambientes Python de projetos parados. Cada item diz o que acontece depois de apagar. Dá para buscar, ordenar, ocultar grupos, repetir a última escolha ou pedir 10, 20 ou 30 GB e deixar que ele marque a partir do mais seguro.
- **Vale a pena olhar:** no fim da Limpeza, as pastas grandes de programas em que nada muda há 90 dias, mesmo de programas que o Faxina não conhece. Ele só avisa e mostra onde ficam; quem decide é você.
- **Simulação antes de tudo:** você vê os caminhos e os comandos exatos, na ordem em que vão rodar. Nada é apagado sem passar por ela e por uma confirmação.
- **Relatório:** compara o espaço livre antes e depois. Arquivo em uso não é apagado, e o relatório mostra qual programa está com ele aberto.
- **Explorar:** mostra as maiores pastas, em lista ou em mapa, com o que dá para limpar em azul, e os maiores arquivos. Conta uma vez só o arquivo que aparece em várias pastas, por isso o número pode ser menor que o do Explorer.
- **Histórico:** quanto cada mês devolveu, o que enche de novo, o que mais cresceu e, se um disco vem perdendo espaço, em quanto tempo ele enche. Fica só neste computador.
- **Check-up:** em alguns computadores, um defeito faz o Windows guardar programas que já fecharam, e a memória some sem o Gerenciador de Tarefas mostrar o motivo. O check-up abre 20 processos pequenos do próprio Faxina, confere se eles saíram da memória e diz o que fazer se não saíram. Também mostra quais programas estão usando a memória agora, cada um somado com o que abriu, e quais abrem com o Windows. Só lê: não fecha programas nem promete acelerar o computador.
- **Prazo por pasta:** você diz depois de quantos dias um projeto conta como parado, com um número para cada pasta.
- **Regras suas:** diga o nome de uma pasta gerada que só você conhece, como `obj` ao lado de `*.csproj`. O Faxina só a oferece em projeto parado, só se o git ignora a pasta e enxerga o arquivo ao lado, e nunca marcada.
- **Mudar o cache de lugar:** se outro disco tem mais espaço livre, mostra o comando que leva o cache do npm ou do pip para lá e depois acha o que ficou para trás. Depois, o Ctrl+K mostra como trazer de volta.
- **Teclado:** Ctrl+K busca qualquer ação, menos apagar.

Ao abrir a janela, o Faxina consulta o GitHub uma vez. Se houver uma versão estável mais nova, um link na lateral abre a publicação no navegador. Você pode desligar a consulta em **Ajustes → Verificar atualizações ao abrir**. Não há download automático, telemetria nem envio de dados da análise. A limpeza funciona sem internet e o programa não fica na bandeja.

## Linha de comando

Lista e simula, e nunca apaga. Limpar é sempre pela janela.

```powershell
.\faxina.exe list | Out-Host
.\faxina.exe simulate npm pip | Out-Host
.\faxina.exe list --json | ConvertFrom-Json
```

`simulate` sem nomes simula o que viria marcado. Mantenha o `|`: sem ele, o terminal não espera a resposta. Valem os mesmos ajustes da janela, inclusive as pastas protegidas. Códigos de saída: 0 deu certo, 1 falhou, 2 comando desconhecido. A lista completa está em `faxina help`.

## Segurança

- A exclusão é **permanente**: os arquivos não vão para a Lixeira.
- As pastas que você protege em Ajustes nunca são tocadas. A lista é conferida de novo no instante de apagar. Não vale para a Lixeira e o Docker.
- Itens que perdem dados (conversas antigas, Lixeira) nunca vêm marcados, e "marcar tudo" não os inclui.
- Windows, Arquivos de Programas, discos virtuais do Docker e do Android e a loja do pnpm nunca são apagados direto.
- A permissão de administrador só é pedida na varredura turbo, por um processo separado que lê o índice do disco e fecha.

## Compilar

Precisa do Rust (a versão certa é instalada sozinha pelo `rust-toolchain.toml`) e do Visual Studio Build Tools com C++.

```powershell
cargo build --release
```

O programa fica em `target\release\faxina.exe`. A primeira compilação demora, porque a interface vem do código-fonte do Rune.

Para ver uma tela com dados de exemplo, sem tocar no disco:

```powershell
cargo run -- --scene limpeza --theme dark
```

Testes: `cargo test`.

## Como está organizado

| Pasta | O que tem |
| --- | --- |
| `crates/disk` | Leitura do disco, exclusão segura e quem está usando um arquivo |
| `crates/core` | Lista do que pode ser limpo, simulação, limpeza e relatório |
| `crates/app` | A interface |

## Créditos

Interface feita com [Rune](https://github.com/anomalyco/rune). A leitura rápida do NTFS segue ideias do [rsdirstat](https://github.com/rikshot/rsdirstat) (MIT). Licença [MIT](LICENSE). Licenças do que vem dentro dele: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
