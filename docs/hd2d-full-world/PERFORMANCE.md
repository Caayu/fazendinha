# Desempenho

Máquina-alvo: Ryzen 7 5800X · Radeon RX 7700 XT · 32 GB · Windows 11 Pro · monitor 3840×2160 @
120 Hz (escala 200 %). Executável **release** (`cargo build --release`, Vulkan via wgpu), vsync
desligado, `--benchmark <json> --bench-seconds 10`, resolução em pixels físicos (override de
escala 1,0; a superfície realmente renderizada é registrada em `surface_physical`).

Como o benchmark mede (`showcase.rs`):

* 12 cenas: Fazenda de dia andando, à noite andando, com chuva; Vila de dia andando e à noite;
  Casa; Taverna; Montanha; Mina andar 60; Fazenda com zoom afastado; loja aberta (UI); e um
  estresse de **transições** (troca entre 10 mapas a cada 12 quadros).
* Cada cena: 2 s de estabilização (o **pico da troca de cena** é relatado à parte como
  `switch_window_*`), depois 10 s em que **todos** os quadros entram nas estatísticas — nenhum
  quadro é descartado.
* `session_*` conta todos os quadros da execução, inclusive início do programa e compilação de
  shaders.
* Memória: `bench.ps1` amostra o conjunto de trabalho e os bytes privados do processo a cada 0,5 s (arquivos
  `evidence/performance/*_memory.csv`).

JSONs completos em `evidence/performance/`.

## Metas

| Meta | Resultado | Situação |
|---|---|---|
| 1440p ≥ 120 FPS médio | 164–267 FPS por cena na execução mais lenta (A); 353–503 na B | **Atingida** em todas as cenas e nas duas execuções |
| 4K ≥ 60 FPS | 274–325 FPS por cena | **Atingida** |
| WebGPU 1080p ≥ 60 FPS | 120 FPS em todas as 12 cenas a 1920×1080 físicos (teto da tela de 120 Hz) | **Atingida** (ver “Navegador”) |

## Desktop — resultados por cena

As execuções A e B de 1440p usam o mesmo binário e as mesmas cenas; a A rodou logo depois do
build do `.wasm` e ficou com cerca de metade do FPS da B. Hipótese (não comprovada): disputa de
CPU com processos em segundo plano — os quadros duram 2–6 ms e são limitados pela CPU, então
variam muito entre execuções. As duas ficam registradas; a A é o pior caso observado.

### 1440p — execução A (logo após o build web; máquina ocupada)

Superfície 2560×1440, 30424 quadros em 144.1 s. Média das cenas **210 FPS**, pior cena farm_rain **164 FPS**. Sessão inteira (inclui início e compilação de shaders): 3 quadros > 50 ms, pior 213.6 ms.

| Cena | FPS médio | P50 ms | P95 ms | P99 ms | Máx ms | > 16,7 ms | > 33 ms | Troca de cena: pior ms / > 50 ms | Construção da cena ms |
|---|---|---|---|---|---|---|---|---|---|
| farm_day_walk | 206.8 | 4.74 | 5.22 | 5.44 | 7.56 | 0 | 0 | 213.6 / 2 | — (cache) |
| farm_night_walk | 166.3 | 5.93 | 6.55 | 8.26 | 11.25 | 0 | 0 | 61.8 / 1 | — (cache) |
| farm_rain | 164.3 | 6.06 | 6.45 | 6.94 | 8.55 | 0 | 0 | 8.6 / 0 | — (cache) |
| town_day_walk | 207.4 | 4.79 | 5.31 | 5.72 | 7.63 | 0 | 0 | 20.0 / 0 | 13.0 |
| town_night | 205.7 | 4.83 | 5.33 | 5.75 | 7.59 | 0 | 0 | 7.6 / 0 | — (cache) |
| farmhouse | 217.5 | 3.81 | 6.18 | 6.42 | 8.37 | 0 | 0 | 6.0 / 0 | 0.2 |
| tavern | 233.9 | 4.06 | 5.24 | 5.50 | 7.51 | 0 | 0 | 6.1 / 0 | 0.2 |
| mountain | 192.1 | 5.24 | 5.99 | 6.30 | 8.28 | 0 | 0 | 10.7 / 0 | 6.3 |
| mine_floor_60 | 267.6 | 3.76 | 4.07 | 4.25 | 6.40 | 0 | 0 | 6.0 / 0 | 0.5 |
| farm_zoomed_out | 168.3 | 5.92 | 6.32 | 6.58 | 8.57 | 0 | 0 | 8.1 / 0 | — (cache) |
| ui_shop_open | 245.7 | 4.08 | 4.42 | 4.62 | 6.83 | 0 | 0 | 6.9 / 0 | 0.3 |
| map_transitions | 249.4 | 3.70 | 5.78 | 6.28 | 8.15 | 0 | 0 | 0.0 / 0 | 0.2, 0.1, 0.2, 0.2 |

### 1440p — execução B

Superfície 2560×1440, 60050 quadros em 144.1 s. Média das cenas **416 FPS**, pior cena tavern **353 FPS**. Sessão inteira (inclui início e compilação de shaders): 2 quadros > 50 ms, pior 170.6 ms.

| Cena | FPS médio | P50 ms | P95 ms | P99 ms | Máx ms | > 16,7 ms | > 33 ms | Troca de cena: pior ms / > 50 ms | Construção da cena ms |
|---|---|---|---|---|---|---|---|---|---|
| farm_day_walk | 371.4 | 2.63 | 3.26 | 3.82 | 5.08 | 0 | 0 | 170.6 / 2 | — (cache) |
| farm_night_walk | 375.8 | 2.64 | 2.98 | 3.28 | 4.10 | 0 | 0 | 3.8 / 0 | — (cache) |
| farm_rain | 363.7 | 2.72 | 3.06 | 3.31 | 4.39 | 0 | 0 | 3.8 / 0 | — (cache) |
| town_day_walk | 497.2 | 1.97 | 2.29 | 2.79 | 4.12 | 0 | 0 | 24.1 / 0 | 12.8 |
| town_night | 496.0 | 1.97 | 2.33 | 2.86 | 4.13 | 0 | 0 | 4.1 / 0 | — (cache) |
| farmhouse | 449.4 | 2.17 | 2.92 | 3.20 | 4.92 | 0 | 0 | 4.4 / 0 | 0.2 |
| tavern | 353.4 | 2.41 | 5.01 | 5.40 | 7.10 | 0 | 0 | 5.3 / 0 | 0.2 |
| mountain | 355.4 | 2.15 | 4.45 | 4.94 | 5.84 | 0 | 0 | 10.3 / 0 | 6.1 |
| mine_floor_60 | 415.2 | 1.83 | 3.66 | 3.90 | 5.92 | 0 | 0 | 5.0 / 0 | 0.5 |
| farm_zoomed_out | 366.0 | 2.69 | 3.03 | 3.39 | 7.71 | 0 | 0 | 5.2 / 0 | — (cache) |
| ui_shop_open | 502.6 | 1.95 | 2.30 | 2.78 | 4.69 | 0 | 0 | 14.7 / 0 | 0.2 |
| map_transitions | 445.9 | 1.85 | 4.43 | 5.00 | 6.46 | 0 | 0 | 0.0 / 0 | 0.2, 0.1, 0.2, 0.2 |

### 4K (3840×2160)

Superfície 3840×2160, 43512 quadros em 144.1 s. Média das cenas **305 FPS**, pior cena mountain **274 FPS**. Sessão inteira (inclui início e compilação de shaders): 2 quadros > 50 ms, pior 167.9 ms.

| Cena | FPS médio | P50 ms | P95 ms | P99 ms | Máx ms | > 16,7 ms | > 33 ms | Troca de cena: pior ms / > 50 ms | Construção da cena ms |
|---|---|---|---|---|---|---|---|---|---|
| farm_day_walk | 284.3 | 3.15 | 4.74 | 16.58 | 26.71 | 26 | 0 | 167.9 / 2 | — (cache) |
| farm_night_walk | 312.2 | 3.15 | 3.90 | 4.45 | 7.23 | 0 | 0 | 5.8 / 0 | — (cache) |
| farm_rain | 298.8 | 3.28 | 4.11 | 4.81 | 7.78 | 0 | 0 | 6.0 / 0 | — (cache) |
| town_day_walk | 307.7 | 3.17 | 3.96 | 5.76 | 6.29 | 0 | 0 | 23.8 / 0 | 12.6 |
| town_night | 303.5 | 3.20 | 4.14 | 5.89 | 7.02 | 0 | 0 | 6.9 / 0 | — (cache) |
| farmhouse | 324.3 | 3.18 | 4.08 | 4.56 | 11.90 | 0 | 0 | 6.4 / 0 | 0.2 |
| tavern | 313.7 | 3.35 | 4.26 | 6.15 | 8.02 | 0 | 0 | 5.0 / 0 | 0.2 |
| mountain | 273.6 | 3.59 | 4.96 | 6.79 | 7.46 | 0 | 0 | 13.5 / 0 | 6.2 |
| mine_floor_60 | 319.1 | 2.88 | 4.89 | 5.25 | 6.08 | 0 | 0 | 5.7 / 0 | 0.8 |
| farm_zoomed_out | 285.5 | 3.47 | 4.22 | 4.71 | 6.39 | 0 | 0 | 5.9 / 0 | — (cache) |
| ui_shop_open | 315.1 | 3.00 | 4.73 | 5.21 | 6.22 | 0 | 0 | 15.7 / 0 | 0.3 |
| map_transitions | 325.3 | 3.06 | 4.61 | 5.95 | 7.85 | 0 | 0 | 0.0 / 0 | 0.2, 0.1, 0.2, 0.4 |

### 1080p

Superfície 1920×1080, 58143 quadros em 144.1 s. Média das cenas **405 FPS**, pior cena farm_rain **298 FPS**. Sessão inteira (inclui início e compilação de shaders): 2 quadros > 50 ms, pior 218.4 ms.

| Cena | FPS médio | P50 ms | P95 ms | P99 ms | Máx ms | > 16,7 ms | > 33 ms | Troca de cena: pior ms / > 50 ms | Construção da cena ms |
|---|---|---|---|---|---|---|---|---|---|
| farm_day_walk | 327.5 | 2.99 | 3.72 | 4.42 | 6.48 | 0 | 0 | 218.4 / 2 | — (cache) |
| farm_night_walk | 312.6 | 3.15 | 3.88 | 4.42 | 6.41 | 0 | 0 | 5.6 / 0 | — (cache) |
| farm_rain | 298.4 | 3.30 | 4.08 | 4.62 | 8.79 | 0 | 0 | 5.0 / 0 | — (cache) |
| town_day_walk | 402.8 | 2.38 | 3.42 | 3.96 | 6.07 | 0 | 0 | 24.7 / 0 | 13.3 |
| town_night | 408.8 | 2.35 | 3.30 | 3.90 | 5.65 | 0 | 0 | 4.8 / 0 | — (cache) |
| farmhouse | 380.9 | 2.50 | 3.73 | 4.33 | 5.38 | 0 | 0 | 4.4 / 0 | 0.2 |
| tavern | 420.7 | 2.24 | 3.65 | 4.08 | 6.10 | 0 | 0 | 4.4 / 0 | 0.3 |
| mountain | 391.3 | 2.31 | 3.97 | 4.26 | 5.83 | 0 | 0 | 13.1 / 0 | 7.0 |
| mine_floor_60 | 551.3 | 1.78 | 2.17 | 2.48 | 4.73 | 0 | 0 | 5.0 / 0 | 0.5 |
| farm_zoomed_out | 365.0 | 2.68 | 3.19 | 3.65 | 4.72 | 0 | 0 | 5.3 / 0 | — (cache) |
| ui_shop_open | 519.4 | 1.89 | 2.16 | 2.44 | 6.76 | 0 | 0 | 14.4 / 0 | 0.3 |
| map_transitions | 482.5 | 1.77 | 3.94 | 4.54 | 6.29 | 0 | 0 | 0.0 / 0 | 0.2, 0.1, 0.2, 0.2 |

## Aquecimento × travadas de jogo

Separação pedida pela especificação:

| Tipo | Onde aparece | Medido |
|---|---|---|
| **Início do programa** (criação do dispositivo, primeiro quadro, primeiras pipelines) | `switch_window` da primeira cena (`farm_day_walk`) | 167,9–218,4 ms, 2 quadros > 50 ms, em todas as execuções |
| **Aquecimento de shader** na primeira combinação nova de iluminação (primeira noite) | `switch_window` de `farm_night_walk` na execução A | 61,8 ms, 1 quadro (não se repete: nas execuções B, 4K e 1080p ficou ≤ 5,8 ms) |
| **Construção de cena** ao entrar num mapa pela primeira vez | `scene_builds_ms` | Vila 12,6–13,3 ms, Montanha 6,1–7,0 ms, interiores 0,1–0,4 ms, Mina 0,5–0,8 ms; com cache: 0 |
| **Jogo em regime** (andar, chuva, noite, UI, mina) | P99/máx das cenas | Nenhum quadro > 33 ms em nenhuma cena de nenhuma execução; o pior P99 foi 16,6 ms (4K, `farm_day_walk`, logo após o início) |
| **Aba suspensa** (navegador) | — | Não se aplica ao desktop; no navegador o rastreador rAF zera o delta ao ocultar a aba (o tempo oculto não vira “travada”) |

## Pré-aquecimento de shaders (OPEN-05, D-20)

Desde esta etapa o jogo prepara as pipelines atrás do painel “Preparando os gráficos” antes do
título (28 visuais numa fazenda descartável, até o renderizador não ter nada compilando). As
tabelas por cena acima são de antes dele; esta seção compara com e sem (`--no-warmup` /
`?warmup=0`), mesmo binário, mesma máquina.

**Desktop, 1440p release** (`evidence/performance/bench_1440_*`):

| Execução | Painel de carregamento | Quadros > 50 ms depois do painel | Pior quadro depois do painel | Início do jogo (`farm_day_walk`, janela de troca) |
|---|---|---|---|---|
| Com pré-aquecimento (A) | 1,42 s, 59 pipelines (2 quadros > 50 ms, pior 203 ms, atrás do painel) | **0** | 36,1 ms | 22,8 ms |
| Com pré-aquecimento (B) | 1,20 s, 59 pipelines (2 quadros > 50 ms, pior 219 ms, atrás do painel) | **0** | 28,0 ms | 28,0 ms |
| Sem (`--no-warmup`) | — | 3 | 125,7 ms | **125,7 ms, 3 quadros > 50 ms** |

Na jornada (1600×900) o painel durou 1,7–2,0 s. A execução A ficou travada em exatamente 60 FPS
da terceira cena em diante (`farm_rain` até o fim), o que não se repetiu na B com o mesmo binário
nem em nenhuma outra execução; parece limite de quadros externo (driver/sistema), **não
explicado**. A B tem 297–494 FPS por cena, na faixa das execuções anteriores.

**Navegador** — Chrome 158 do usuário (Claude in Chrome), WebGPU na RX 7700 XT, janela 1920×945
CSS, DPR 2, **superfície 3840×1890** (não é a mesma de 1920×1080 da tabela anterior, que usou o
painel do app; os números não se comparam diretamente com ela). `evidence/web/web_bench_warmup_ab_chrome.json`:

| Execução | Painel de carregamento | Início do jogo (`farm_day_walk`, janela de troca) | Quadros > 50 ms depois do painel |
|---|---|---|---|
| `?bench=1` (com) | **7,8 s**, 42 pipelines, 8 quadros > 50 ms (pior 3,07 s) atrás do painel; `farm_day` 4,3 s, `farm_zoomed_out` 1,9 s | **42,3 ms, 0 quadros > 50 ms** | 16 — todos de ~1 s (1001–1008 ms), ver abaixo |
| `?bench=1&warmup=0` (sem) | 0,45 s | **2213,9 ms, 6 quadros > 50 ms** (+ um de 307 ms logo depois) | 12 — 7 do início + 5 de ~1 s |

* **O que melhorou:** a travada de 2,2 s ao entrar no jogo (e a de 307 ms logo depois) saiu da
  tela de jogo e foi para trás do painel, com o progresso “Preparando os gráficos: N de 28 cenas”.
* **O custo:** o painel fica **7,8 s** no navegador (5,0 s numa recarga seguinte com o código em
  cache), mais que a travada que ele substitui, porque também compila o que só seria usado depois
  (noite, interiores, mina). `?warmup=0` continua disponível.
* **Quadros de ~1 s, nas duas execuções:** 1001–1008 ms, em cenas diferentes a cada execução
  (com: noite, Casa, Taverna, loja; sem: Vila à noite, Mina), inclusive no meio de cenas já
  estáveis. O valor quase constante de 1 s é típico de o navegador limitar a aba a 1 quadro/s
  (janela sem foco ou coberta); numa amostra de 6 s com a janela em primeiro plano houve 720
  quadros e nenhum > 50 ms. **Não comprovado** — fica como OBS-02, sem ser descontado das contagens.

## Memória do processo

Duas medidas por amostra (`bench.ps1`, a cada 0,5 s): **conjunto de trabalho** (RAM física em
uso) e **bytes privados** (memória reservada pelo processo, incluindo o que o driver de vídeo
mapeia nele — por isso fica perto de 0,9–1,1 GB).

| Execução | Conj. de trabalho: 1º quarto / último quarto / pico | Bytes privados: 1º quarto / último quarto / pico |
|---|---|---|
| 1440p A | 446 / 495 / 497 MB | 968 / 1041 / 1043 MB |
| 1440p B | 328 / 363 / 369 MB | 840 / 882 / 894 MB |
| 4K | 325 / 360 / 368 MB | 1084 / 1135 / 1152 MB |
| 1080p | 324 / 362 / 366 MB | 835 / 887 / 891 MB |

A memória sobe enquanto as cenas entram no cache (cada mapa visitado pela primeira vez). O teste
de vazamento é o soak abaixo.

> Correção nesta revisão: a primeira versão desta tabela dizia “bytes privados”, mas os números
> eram do conjunto de trabalho. O `bench.ps1` gravava o CSV com vírgula decimal (Windows em
> pt-BR), e o resumo lia as colunas erradas. O script agora grava com ponto decimal, e os quatro
> CSVs antigos foram relidos com as colunas certas.

## Soak de transições (vazamento)

Comando: `--benchmark <json> --soak-seconds N` (release, 1920×1080, vsync desligado). Só a fase
de transições: troca de mapa a cada 12 quadros pelos 11 mapas, entrando num **andar novo da mina
a cada ciclo** (andar 1 + 7k mod 100, sempre uma construção nova — o cache guarda um andar só).

### Resultado: 10 minutos no Vulkan (backend padrão)

| Medida | Valor |
|---|---|
| Quadros | 290.954 em 600 s (484,9 FPS médio) |
| P50 / P95 / P99 / máx | 1,76 / 3,97 / 4,58 / 172,85 ms |
| Quadros > 16,7 / > 33 / > 50 ms | 6 / 2 / 2 |
| Transições de mapa | 24.246 |
| Cenas construídas (andares novos) | 2.213 — média 0,56 ms, máx 13,07 ms |
| Cenas no cache ao fim | 11 (limite respeitado) |
| Travamentos / encerramentos | nenhum; saída normal (código 0) |
| Conjunto de trabalho (1º → último quarto; pico) | 363 → 378 MB; 380 MB |
| Bytes privados (1º → último quarto; pico) | 885 → 907 MB; 914 MB |

Os 2 quadros > 50 ms: no soak a medição começa no primeiro quadro, então inclui o início do
programa. Todas as execuções têm exatamente 2 quadros > 50 ms no início (167–218 ms), e o pior
aqui foi 172,9 ms. Não há marca de tempo por quadro para provar que são esses — é a leitura mais
provável, não certeza.

### As transições vazam? Contagens do jogo a cada 30 s

Segundo soak (5 min, mesmo binário final) com sondas (`soak_probe` em `showcase.rs`) que contam
entidades e cada tipo de asset que cenas e atores criam
(`evidence/performance/soak_vulkan_probes_300s.json`):

| t (s) | Cenas construídas | Cenas no cache | Entidades | Malhas | Imagens | Materiais padrão | Materiais próprios |
|---|---|---|---|---|---|---|---|
| 0 | 1 | 1 | 1300 | 65 | 135 | 70 | 56 |
| 30 | 119 | 11 | 1110 | 127 | 174 | 107 | 58 |
| 60 | 229 | 11 | 1183 | 138 | 177 | 110 | 58 |
| 90 | 339 | 11 | 1100 | 114 | 177 | 110 | 58 |
| 120 | 452 | 11 | 1107 | 114 | 177 | 110 | 58 |
| 150 | 565 | 11 | 1098 | 114 | 177 | 110 | 58 |
| 180 | 678 | 11 | 1098 | 114 | 177 | 110 | 58 |
| 210 | 791 | 11 | 1107 | 114 | 177 | 110 | 58 |
| 240 | 904 | 11 | 1107 | 114 | 177 | 110 | 58 |
| 270 | 1016 | 11 | 1098 | 114 | 177 | 110 | 58 |

Depois do primeiro ciclo completo, **677 andares novos construídos e descartados (t = 90 → 270 s)
não deixaram nada para trás**: malhas, imagens e materiais ficam constantes e as entidades só
variam com o mapa que está na tela no instante da amostra (1098–1107). 12.309 transições, 1.128
construções, cache em 11. **As transições não vazam.**

### O que faz a memória do processo subir

Mesmo com as contagens constantes, a memória do processo sobe devagar e **em degraus**: no soak de
10 min, aos 36, 70, 137, 272 e 543 s (+1,3, +1,3, +2,5, +6,0, +11,0 MB). O intervalo dobra a cada
degrau, e a ~485 FPS esses instantes são aqueles em que o número de quadros passa por 2¹⁴, 2¹⁵,
2¹⁶, 2¹⁷ e 2¹⁸. É o padrão de um buffer que cresce **por quadro**, dobrando de capacidade, e não
por transição. O conjunto de trabalho sobe ~48 bytes por quadro.

Controles sem transições e sem o benchmark (`--showcase`, jogo normal parado na fazenda):

| Execução | Conj. de trabalho (min 1 → fim) | Bytes privados (min 1 → fim) | Leitura |
|---|---|---|---|
| Vulkan, FPS sem limite, 5 min | 334 → 341 MB | 858,6 → 869,2 MB, em degraus | O crescimento existe sem transição e sem o benchmark |
| DX12 (`WGPU_BACKEND=dx12`), FPS sem limite, 5 min | 645 → 649 MB | 1091,3 → 1094,3 MB; **plano do min 3 ao 5** (1094,2–1094,3) | No DX12 estabiliza: depende do caminho Vulkan |
| Vulkan com vsync (120 Hz, o padrão do jogo), 10 min | 324 → 335 MB | 811,1 → 852,4 MB; **plano do min 8 ao 10** (852,1–852,4) | Inclui um salto único de +33 MB aos 437 s; depois estável |
| Soak DX12 com transições, 5 min (com o build web rodando ao mesmo tempo) | 684 → 698 MB | 1086,6 → 1099,2 MB | Subiu ~13 MB em 4 min; as contagens do jogo não crescem, então fica no alocador do wgpu/driver (hipótese, não comprovada no DX12) |

**Conclusão:** o portão 20 (transições sem vazamentos) passa — as contagens do jogo são
constantes. Fica registrado, sem esconder, o **OPEN-04**: no Vulkan com FPS sem limite, a
memória do processo cresce ~1,4 MB/min por algo fora das contagens do jogo e proporcional aos
quadros. Com vsync ficou estável nos últimos 3 dos 10 minutos. Uma sessão de horas com FPS
ilimitado não foi medida. CSVs e JSONs em `evidence/performance/` (`soak_*`, `control_*`).

## Tempo de carregamento

* Desktop: janela visível 934 ms após o início do processo (execução A, medida por `bench.ps1`);
  o título aparece no primeiro quadro.
* Desktop com pré-aquecimento: painel “Preparando os gráficos” por 1,2–2,0 s antes do título.
* Navegador: 3,6 s até o título estável numa recarga com cache (antes do pré-aquecimento); com
  ele, o painel fica 7,8 s na primeira carga e 5,0 s numa recarga (Chrome 158, superfície
  3840×1890); ver “Pré-aquecimento”.

## Navegador

Navegador: **Chromium 156.0.8078.100** (painel de navegador do app Claude Desktop, Electron)
com WebGPU em hardware — adaptador AMD RDNA 3 (RX 7700 XT), backend `BrowserWebGpu` no log do
Bevy. DPR 2; viewport 960×540 CSS → superfície **1920×1080 física** (`surface_physical`). Perfil
gráfico Web. `?bench=1` sobre o `.wasm` release (62,3 MB transferidos). O `requestAnimationFrame`
do navegador segue a taxa da tela (120 Hz), então **120 FPS é o teto**: todas as cenas ficaram
nele. JSON em `evidence/web/web_bench_1080p.json`.

Superfície 1920×1080, 14071 quadros em 120,2 s. Mesmas 12 cenas do desktop, 8 s cada após 2 s
de estabilização.

| Cena | FPS médio | P50 ms | P95 ms | P99 ms | Máx ms | > 16,7 ms | > 33 ms | Troca de cena: pior ms / > 50 ms | Construção da cena ms |
|---|---|---|---|---|---|---|---|---|---|
| farm_day_walk | 120.0 | 8.30 | 8.90 | 9.60 | 12.40 | 0 | 0 | **2114.9 / 4** (início) | — (cache) |
| farm_night_walk | 120.0 | 8.30 | 8.80 | 9.30 | 11.00 | 0 | 0 | 10.8 / 0 | — (cache) |
| farm_rain | 120.0 | 8.30 | 8.80 | 9.30 | 15.90 | 0 | 0 | 11.1 / 0 | — (cache) |
| town_day_walk | 120.0 | 8.30 | 8.80 | 9.20 | 12.20 | 0 | 0 | 41.8 / 0 | 16.0 |
| town_night | 120.0 | 8.30 | 8.80 | 9.30 | 13.70 | 0 | 0 | 12.5 / 0 | — (cache) |
| farmhouse | 120.0 | 8.30 | 8.80 | 9.80 | 11.40 | 0 | 0 | 10.9 / 0 | 1.1 |
| tavern | 120.0 | 8.30 | 8.90 | 9.40 | 11.50 | 0 | 0 | 11.6 / 0 | 0.3 |
| mountain | 120.0 | 8.30 | 8.90 | 9.30 | 13.80 | 0 | 0 | 22.6 / 0 | 6.5 |
| mine_floor_60 | 120.0 | 8.30 | 8.80 | 9.40 | 12.00 | 0 | 0 | 14.7 / 0 | 0.7 |
| farm_zoomed_out | 120.0 | 8.30 | 8.90 | 9.30 | 11.10 | 0 | 0 | 15.6 / 0 | — (cache) |
| ui_shop_open | 120.0 | 8.30 | 8.80 | 9.40 | 13.50 | 0 | 0 | 30.1 / 0 | 0.3 |
| map_transitions | 120.0 | 8.30 | 9.30 | 11.20 | 14.60 | 0 | 0 | 0.0 / 0 | 0.2, 0.2, 0.1, 0.2 |

**Aquecimento × jogo, no navegador:**

* **Início:** a primeira janela de troca (`farm_day_walk`) tem **4 quadros > 50 ms, o pior com
  2114,9 ms**. É a criação das pipelines WebGPU e a compilação dos shaders pelo navegador,
  muito mais lenta que no desktop (168–218 ms). Acontece com a tela de carregamento recém-tirada,
  antes do título responder. Não é escondida: é a principal travada do navegador
  (NEXT_TASKS: pré-aquecer pipelines).
* **Primeira visita à Vila:** construção de 16 ms; a janela de troca chega a 41,8 ms (um quadro).
* **Jogo em regime:** nenhum quadro > 16,7 ms em nenhuma cena; P99 ≤ 11,2 ms.
* **Aba suspensa:** o rastreador rAF da página zera o delta em `visibilitychange`, então o tempo
  com a aba oculta não vira “travada”. O benchmark rodou com o painel visível o tempo todo.

**Carregamento** (servidor local `serve-web.mjs`, mesma máquina):

* `.wasm` de 62,3 MB transferido em 99–127 ms (rede local — numa conexão real o download domina:
  por cálculo, ~5 s a 100 Mbit/s; não medido).
* Recarga com o código já em cache do navegador: módulo pronto e canvas dimensionado antes de
  0,6 s; título renderizando estável (30 quadros seguidos < 20 ms) **3,6 s** após o início da
  navegação.
* Primeira carga fria: não foi medida de forma limpa (o painel estava oculto e o navegador
  pausa o rAF nesse estado), então não há número para ela.

**Memória do navegador:** não medida (o processo da aba no Electron não é exposto como no
Gerenciador de Tarefas do Chrome) — NEXT_TASKS #8.

### Estabilização: antes × depois (Chrome 158)

As duas versões foram compiladas e medidas na mesma sessão do Chrome do usuário
(`evidence/stabilization/web/`, detalhes em TEST_REPORT §1c):
- **Regime:** p50 de 8,3 ms em todas as 12 cenas nas duas; pior p95 9,4 → 10,0 ms.
- **Memória:** linear do WASM 172,1 → 158,5 MB.
- **Carregamento:** recarga 5,1 s (base) e 3,6 s (atual).
- **Console:** nenhum erro de shader.
- **Picos:** presentes nas duas e em cenas diferentes, entre eles um quadro de 46,9 s na versão
  atual; batem com a janela do Chrome coberta e não com o jogo. O primeiro carregamento da versão
  atual travou uma vez (sem erro; a recarga carregou). Sem execução limpa em primeiro plano,
  continua OBS-02 / NEXT_TASKS #4b.

## Não medido

* Hardware modesto (GPU integrada/notebook): **não testado** — nenhuma afirmação de
  compatibilidade é feita (NEXT_TASKS #7).
