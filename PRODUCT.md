# Product

## Users
Desenvolvedores no Windows 11 cujo SSD enche de cache toda semana: Node, Python, Rust, Docker, Android, VS Code e agentes de IA. Chegam com pressa, com o disco no vermelho, e hoje resolvem copiando comandos à mão.

## Purpose
Mostrar em segundos o que ocupa o disco e devolver espaço sem quebrar nada. Sucesso: abrir, entender, limpar e fechar em menos de dois minutos, sabendo exatamente o que foi apagado.

Também verifica, quando a pessoa pede, se os programas fechados estão saindo da memória, um problema que o Gerenciador de Tarefas não mostra, quem a está usando agora e o que abre com o Windows. Fechar e desligar continua com a pessoa.

## Principles
- **Nada some sem ser mostrado antes.** Sempre: simulação, confirmação, limpeza, relatório. O que a pessoa oculta na lista também fica fora da limpeza.
- **O tamanho é o tamanho de verdade.** Espaço físico no disco; hard link conta uma vez. Estimativa é chamada de estimativa.
- **Cada item diz o que você perde.** "Será baixado de novo" é diferente de "o histórico de conversas some".
- **Na dúvida, não apaga.** A lista do que nunca pode ser apagado vale no momento da exclusão, não só na tela.
- **Lembra só aqui.** O histórico fica neste computador e nunca marca sozinho o que perde dados.
- **Apagar é sempre na janela.** A linha de comando e o Ctrl+K fazem todo o resto: apagar exige ver a simulação e confirmar.
- **Diagnóstico não é promessa.** O check-up só lê, diz o que não sabe e não oferece "acelerar" nem "liberar RAM". O Faxina nunca encerra um programa que a pessoa abriu.
- **Só enquanto a janela está aberta.** Sem serviço nem telemetria. A única consulta externa do Faxina é a verificação de versão no GitHub ao abrir a janela. Pode ser desligada em Ajustes. A análise e a limpeza funcionam sem internet.

## Constraints
Nativo (Rust + Rune), sem administrador por padrão, claro e escuro, português e inglês, teclado e leitor de tela.

## Fora da primeira versão
Aviso automático de pouco espaço, compactação do disco virtual do Docker, instalador, página de apresentação.
