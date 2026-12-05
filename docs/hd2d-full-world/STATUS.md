# Status — Cozy HD-2D, mundo completo

Branch `feat/cozy-hd2d-full-world` (base `experiment/cozy-hd2d` @ `619b008`). Nada enviado,
mesclado ou publicado; a `main` não foi tocada. **A aprovação final é a validação do usuário
jogando** — este documento resume só o que foi verificado automaticamente e com evidência.

## Resumo

**Pronto para a validação manual.** O HD-2D roda o jogo inteiro — os 11 mapas, a mina de 100
andares em 4 biomas, as estações, o clima e o calendário — sobre a mesma simulação do jogo 2D, no
Windows (Vulkan) e no navegador (WebGPU).

* **Jornada no executável real:** 57/57 passos por toques e teclas (release, 1600×900). Vai do
  título ao Verão e passa por todos os mapas, todas as ligações entre eles, lojas, animais, pesca,
  cozinha, habilidades, decoração, reforma, mina, saves, redimensionamento, importação de save
  antigo e exclusão.
* **Navegador:** Chromium 156 com WebGPU em hardware, 12/12 verificações: novo jogo, cliques,
  salvar, gravação ao ocultar e ao sair, Continuar, importação do 2D com os originais intactos,
  redimensionamento.
* **Testes:** núcleo 24/24, HD-2D 21/21 (inclui os 100 andares), jogo 2D 7/7 sobre o núcleo
  alterado; clippy sem erros (27 avisos de estilo anteriores, nenhum no código desta etapa).
* **Desempenho:** desktop muito acima das metas (1440p 164–503 FPS por cena, 4K 274–325);
  navegador 120 FPS (teto da tela) a 1920×1080.
* **Estabilidade:** nenhum travamento ou fechamento em ~20 min de soak (Vulkan e DX12) e na jornada.
  Transições sem vazamento (contagens de assets constantes).
* **Em aberto, sem esconder:**
  * OPEN-04: memória do processo sobe por quadro no Vulkan com FPS sem limite; estável com vsync.
  * OPEN-05: 2,1 s de compilação de shaders no primeiro quadro do navegador.
  * OPEN-02/03: importar `.faz` no navegador usa `prompt()`; não há rolagem por arrastar o dedo.
  * OBS-01: Karen parando na porta do Armazém.
  * Hardware modesto não foi medido.

## Portões

| # | Portão | Estado | # | Portão | Estado |
|---|---|---|---|---|---|
| 1 | Novo jogo | **PASS** | 14 | Culinária | **PASS** |
| 2 | Carregamento | **PASS** | 15 | Progressão/habilidades | **PASS** |
| 3 | Salvamento | **PASS** | 16 | Decoração/reformas | **PASS** |
| 4 | 11 mapas | **PASS** | 17 | Sono/calendário | **PASS** |
| 5 | Conexões | **PASS** | 18 | Clima/estação | **PASS** |
| 6 | Interiores | **PASS** | 19 | Mina | **PASS** |
| 7 | Movimentação/colisões | **PASS** | 20 | Transições sem vazamentos | **PASS** (OPEN-04 à parte) |
| 8 | Seleção de tiles | **PASS** | 21 | Inputs bloqueados pela UI | **PASS** |
| 9 | Ferramentas/plantações | **PASS** | 22 | Saves antigos | **PASS** |
| 10 | Diálogos/lojas | **PASS** | 23 | Windows nativo | **PASS** |
| 11 | Compra de animais + visual | **PASS** | 24 | Navegador WebGPU real | **PASS** |
| 12 | Alimentação/coleta | **PASS** | 25 | Redimensionamento/resoluções | **PASS** |
| 13 | Pesca | **PASS** | | | |

Evidência de cada portão em TEST_REPORT.md §3. Nenhum BLOCKED.

## Pontuação (com base em evidência)

| Categoria | Máx. | Nota | Por quê (evidência / o que tira ponto) |
|---|---|---|---|
| Paridade de jogabilidade | 25 | **23** | Tudo pela UI na jornada e no navegador. Tiram ponto: importar `.faz` no navegador por `prompt()` (OPEN-02), sem rolagem por arrastar (OPEN-03) e “Carregar outro save” pela pausa sem verificação automática |
| Mapas | 20 | **18** | 11/11, todas as ligações percorridas, 100 andares no teste. Tira ponto: no executável real só o bioma 1 da mina foi jogado; os outros 3 foram jogados pela API do núcleo no teste e vistos em capturas |
| Qualidade visual | 20 | **17** | HD-2D em todos os mapas, estações, horários, chuva e biomas (desktop e navegador). Falta o julgamento do usuário; a mina precisou de correção de luz nesta etapa (BUG-22) |
| Estabilidade | 15 | **13** | 0 travamentos, 57/57, transições sem vazamento. Tiram ponto: OPEN-04 (memória por quadro no Vulkan sem limite de FPS) e a travada de 2,1 s no início no navegador (OPEN-05) |
| Desempenho | 10 | **9** | Todas as metas com folga. Tiram ponto: travadas de aquecimento (desktop 168–218 ms no início; navegador 2,1 s) e hardware modesto não medido |
| Arquitetura | 5 | **5** | Uma simulação só; as correções do núcleo valem para o 2D (7/7 verdes); o HD-2D só desenha e envia comandos |
| Persistência multiplataforma | 5 | **5** | Desktop atômico com backup; navegador com gravação ao ocultar e ao sair; importação do 2D sem tocar nos originais; saves antigos |
| **Total** | **100** | **90** | **Abaixo da meta de 95.** Nenhuma regra de corte se aplica: todos os mapas presentes, nenhum recurso removido, nenhuma perda de save, nenhum travamento, nenhum teste obrigatório falho ou bloqueado, desktop e web executados |

## Onde está cada coisa

| Documento | Conteúdo |
|---|---|
| HANDOFF.md | Como rodar (desktop, navegador, testes, jornada, benchmark) e roteiro de validação manual |
| TEST_REPORT.md | Suítes, jornada passo a passo, portões com evidência, navegador |
| PERFORMANCE.md | FPS, P50/P95/P99/máx, travadas, memória, carregamento, soak, navegador |
| BUG_REGISTRY.md | BUG-01..27 com causa raiz, correção e evidência; abertos |
| PARITY_MATRIX.md | Cada recurso do 2D e como foi verificado no HD-2D |
| MAP_COVERAGE.md | Os 11 mapas, biomas, estações e transições |
| ARCHITECTURE.md · DECISIONS.md · ART_DIRECTION.md | Desenho técnico e decisões |
| NEXT_TASKS.md | O que falta, por impacto |
| RELEASE_NOTES.md | O que muda para quem joga |
| evidence/ | `desktop/` (tour), `journey/` (jornada), `performance/` (JSON + memória), `web/` (navegador) |
