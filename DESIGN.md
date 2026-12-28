# Design

## Tese
**Azul é o espaço que volta.** O app é quase todo preto e cinza neutro. O azul só aparece no que será liberado, na ação principal, na seleção e no foco. Olhar para o azul é ver o ganho.

## Peça central
A **barra do disco**, na largura do conteúdo e em escala real: usado, a liberar (azul) e livre. Marcar um item faz o azul crescer na hora. Durante a limpeza, o azul vira espaço livre. No relatório, ele volta como "De volta", separado do que já estava livre: o ganho fica à vista. É o único momento de animação ensaiada; o resto é resposta curta.

O disco do Windows vem primeiro, com a barra inteira. Cada outro disco com algo na lista ganha uma barra fina, numa linha só, mesmo sem nada marcado.

No mapa e na lista de Explorar, azul é o que a Limpeza oferece. Bloco azul: sai inteiro. Faixa azul no pé: sai uma parte, na proporção. Sempre com a frase "até X dá para limpar", no bloco ou na dica dele. Bloco só com contorno não abre nada.

## Marca
Uma vassoura cheia, branca, inclinada a 45° no quadrado azul do botão principal. São dois desenhos: `icon.svg`, com os cortes das cerdas, de 32 px para cima; `icon-small.svg`, sem os cortes e com o cabo mais grosso, abaixo disso e na lateral do app. O `icon.ico` leva cada tamanho com o seu desenho, e a janela usa ele também. A vassoura é só da marca: no menu, Limpeza usa uma lista marcada.

## Cor (neutros do shadcn)
| Papel | Escuro | Claro |
|---|---|---|
| fundo | `#0a0a0a` | `#ffffff` |
| lateral | `#0f0f0f` | `#fafafa` |
| superfície | `#171717` | `#ffffff` |
| elevado / hover | `#262626` | `#f5f5f5` |
| borda | branco 12%, divisória 8% | `#e5e5e5`, divisória `#ededed` |
| texto | `#fafafa` | `#0a0a0a` |
| texto secundário | `#a3a3a3` | `#525252` |
| azul da barra | `#3b82f6` | `#2563eb` |
| azul em texto | `#60a5fa` | `#1d4ed8` |
| botão principal | `#2563eb`, texto branco | `#2563eb`, texto branco |
| barra: em uso | `#6b6b6b` | `#a3a3a3` |
| barra: livre | `#303030` | `#e2e2e2` |
| perigo | `#ef4444` | `#dc2626` |
| atenção | `#f59e0b` | `#b45309` |

Texto sobre azul usa o azul do botão principal, nunca o da barra. O que já foi devolvido, no Histórico, é cinza.

Cor nunca é o único sinal: risco e erro sempre têm texto ou ícone. Contraste mínimo de 4,5:1.

## Tipografia
Uma família sem serifa. Escala fixa: 12, 13, 14, 16, 20, 28. Tamanhos em GB usam algarismos de largura fixa, alinhados à direita. Monoespaçada só para caminhos e comandos.

## Forma
Raio 8. Borda **ou** sombra, nunca as duas. Listas são linhas com divisória, não grade de cartões. Sem cartão dentro de cartão.

Na lista compacta, o nome e a consequência ficam na mesma linha: o que se perde nunca some, só encurta, e a frase inteira aparece ao passar o mouse e no detalhe.

## Movimento
| O quê | Como |
|---|---|
| Pressionar botão | escala 0,97, ~120 ms |
| Hover | só cor, curto |
| Barra do disco e números | mola sem quique, interrompível |
| Abrir detalhe de item | ~200 ms, saída mais rápida que a entrada |
| Diálogo | escala 0,97 → 1 com opacidade, ~220 ms |
| Troca de tela e atalhos de teclado | sem animação |

Com "reduzir movimento" do Windows ligado, ficam só as mudanças de cor e opacidade.

## Ações
Um botão azul por tela, na ação que a pessoa mais precisa agora: no relatório, é "Tentar o que faltou" enquanto algo ficou por terminar. Lista vazia diz por quê e leva ao próximo passo.

## Texto
Português direto. O botão diz o que faz ("Simular limpeza", "Apagar até 12,4 GB"). Estimativa sempre leva "até". Atalho de teclado aparece ao lado da ação que ele faz. Erro diz o que houve e o que fazer.

## Não fazer
Gradiente em texto, vidro decorativo, brilho colorido, faixa lateral em cartão, número gigante de vitrine, emoji como ícone, alarme vermelho para assustar.
