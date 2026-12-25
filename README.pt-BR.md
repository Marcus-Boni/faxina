<img src="crates/app/assets/icon.png" width="72" alt="">

# Faxina

Limpador de disco para quem programa no Windows. Encontra os caches que as ferramentas de desenvolvimento deixam para trás, mostra o que cada um custa para refazer e apaga só o que você confirmar.

[English](README.md)

> **Em desenvolvimento.** A interface está pronta; o motor de limpeza entra em seguida. Ainda não há versão para baixar.

![Tela de limpeza no tema escuro](docs/limpeza-dark.png)

## O que ele faz

- **Limpeza:** procura caches de npm, pnpm, uv, cargo, NuGet, Gradle, navegadores, editores e agentes de código, além de `node_modules` e `target` de projetos parados. Cada item diz o que acontece depois de apagar.
- **Simulação antes de tudo:** você vê os caminhos e os comandos exatos, na ordem em que vão rodar. Nada é apagado sem passar por ela e por uma confirmação.
- **Relatório:** compara o espaço livre antes e depois. Arquivo em uso não é apagado, e o relatório mostra qual programa está com ele aberto.
- **Explorar:** mostra as maiores pastas e arquivos do disco. Conta uma vez só o arquivo que aparece em várias pastas, por isso o número pode ser menor que o do Explorer.

O Faxina só roda quando você abre. Não fica na bandeja nem envia dados para lugar nenhum.

## Segurança

- A exclusão é **permanente**: os arquivos não vão para a Lixeira.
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

Interface feita com [Rune](https://github.com/anomalyco/rune). A leitura rápida do NTFS segue ideias do [rsdirstat](https://github.com/rikshot/rsdirstat) (MIT). Licença [MIT](LICENSE).
