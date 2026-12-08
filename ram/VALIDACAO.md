# Omega RAM Engine — validação final (27/11/2026, v0.9)

Máquina: 16 GB DDR4 (15,9 GB visíveis), pagefile gerenciado pelo sistema no NVMe, Windows 11 Pro 26200.

## Veredito

| Item do projeto | Status | Evidência |
|---|---|---|
| Compressão de memória (P1) | **comprovado** | Lab A/B: travadas > 50 ms **12 → 0**, pior travada **1440/300 ms → 31/4,8 ms**. Engine instalado reagiu sozinho à falta de memória (2 de 2 testes ponta a ponta). |
| Compressão por aba | **comprovado, com aprendizado** | Abas ociosas: 209 → 5 MB e 91 → 30 MB após 4 min. Aba que puxa a memória de volta (2,7 GB em ~3 min) é detectada e deixada em paz. |
| Gestão de processos sem fechar nada (P2) | **comprovado, inclusive em jogo** | Partida de Valorant: ~70 processos rebaixados e todos restaurados. Lab A/B: releitura do "jogo" com fundo lendo 9 GB **3,15 s → 0,19 s**, páginas do disco **384 mil → 0–13**. |
| Coordenação GPU/RAM | implementado, **não testado em jogo** | Aviso de VRAM transbordando (> 600 MB na RAM do sistema). |
| Pagefile adaptativo | **medido: já correto** | Gerenciado pelo sistema, 25 GB, pico 3,7 GB, limite de commit 41 GB. Guarda horária só avisa se quebrar. |
| Previsão e aprendizado | ativo | Previsão de 60 s; pico aprendido de 89 apps (Opera 9,6 GB, Claude 2,6 GB); P1 preditiva ao abrir app pesado. |
| Leve | **comprovado** | Engine: 0,02–0,04% de CPU, 33 MB, prioridade abaixo do normal. |
| Segurança e recuperação | **comprovado** | Nunca fecha apps; anti-cheat e Defender intocáveis; engine morto à força voltou em 45 s e desfez a P2. Painel recusa alteração sem token/Host local. |

## Teste ponta a ponta (engine instalado, sem simular cliques)

`ram\lab\run-e2e.ps1`: um app sintético ocupa 3,8 GB em ~23 s, simulando um app pesado abrindo.

| | Teste 1 | Teste 2 |
|---|---|---|
| Disponível antes | 3,44 GB | 3,79 GB |
| Mínimo atingido | 0,96 GB | 0,96 GB |
| P1 reagiu sozinha | sim (13:12:59) | sim (13:14:34) |
| Comprimido | 1.197 MB | 552 MB |

**Bug encontrado e corrigido:** o índice de pressão chegava no máximo a ~55 com a RAM cheia. Com 0,96 GB livres, o painel mostrava "moderada", e o gatilho de falta de memória (≥ 55) disparava no limite. Agora o índice nunca fica abaixo do nível de uso físico: com 0,96 GB livres ele dá **80**, coberto por autoteste.

## Linha de base × agora (`perf\measure.ps1`)

| Métrica | Base (26/11 23:52) | Agora (27/11 13:10) | Leitura |
|---|---|---|---|
| Criar processo | 13,6 ms | 14,4 ms | igual (ruído) |
| 1.500 arquivos | 908 ms | 906 ms | igual |
| Latência de acordar thread p99 / p99,9 | 35 / 63 µs | 35 / 63 µs | igual |
| CPU 1 / vários núcleos | 599 / 455 ms | 619 / 457 ms | igual |
| Cópia de memória | 6,48 GB/s | 6,70 GB/s | igual |
| Disponível | 4,99 GB | 4,25 GB | carga diferente: Opera 5,6 → 9,1 GB |
| CPU ociosa | 6,4% | 9,7% | Opera 2,5 → 5,5%, Discord 0,1 → 2,4% |
| Leituras do disco por falta (ocioso) | 3,3/s | 82/s | engine **não agiu** nessa janela; carga diferente |

O engine não deixou nada mais lento: os micro-benchmarks estão dentro do ruído. O ganho dele aparece **sob pressão**, que foi o que os testes A/B e ponta a ponta mediram. Uma foto da RAM ociosa não mostra isso, e a carga mudou entre as duas medições.

## Partida real de Valorant (27/11, 13:20–13:55)

Valorant chegou a usar 6,6 GB de memória privada, com o Opera em 9 GB.

- **P2** baixou a prioridade de ~70 processos de fundo (Opera, OneDrive, Riot Client…) enquanto o jogo estava em foco e **restaurou todos** ao sair. O journal de recuperação ficou vazio no fim.
- **P1** comprimiu 846 MB durante a partida: o Riot Client ocioso (533 MB) e uma aba parada do Opera (313 MB).
- **Vanguard:** o engine **nunca abriu handle** para o jogo. Ele lê o caminho dos executáveis por consulta ao sistema, sem handle. `vgc` e `vgtray` estão na lista de intocáveis.
- **Aviso de VRAM:** não disparou. Valorant é leve para a placa de 8 GB.

Corrigido na v0.9 a partir da partida:

- **Riot Client fora da P1/P2.** Ele não é anti-cheat, mas cuida de party, chat e sessão, ao lado do Vanguard.
- **P2 sem vaivém.** Alt-tab e o carregamento de partida fizeram a P2 restaurar ~63 processos e rebaixá-los de novo 10 s depois, 3 vezes. Agora ela espera 60 s fora de foco, a menos que o jogo tenha fechado.
- **Log mais limpo.** Processos novos do Opera rebaixados durante a sessão entram em silêncio; antes havia uma linha a cada 30–60 s.

Achado colateral: a **camada da GPU estava parada** desde a manhã (processo encerrado; a tarefa não revivia sozinha). Por isso ela não registrou a partida. Ela ganhou o mesmo gatilho de 2 min do engine de RAM, adicionado com 1 UAC. Teste: encerrada à força, voltou sozinha em 51 s.

## O que falta para fechar 100%

- **VRAM transbordando:** precisa de um jogo pesado em VRAM (The Last of Us), agora com a camada da GPU ativa.
- **Opera, decisão sua:** uma aba sozinha ocupa 2,9 GB (Shift+Esc no Opera mostra qual é) e 15 extensões somam ~700 MB.
