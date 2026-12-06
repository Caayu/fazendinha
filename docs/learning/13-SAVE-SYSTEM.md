# 13 · Sistema de save: o formato `FAZ1` e onde ele é guardado

> Pré-requisitos: [02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md), [04-SIMULATION](04-SIMULATION.md). Tempo de leitura: ~30 min.

## O que você vai aprender

* Como um `Game` vira um texto curto, uma seção por linha, e volta; e o que fica de fora.
* **Validar** (`validate_save`), **restaurar** (`from_save`) e **aplicar** (`apply_save`, um leitor
  estrito por seção que nunca entra em pânico).
* Como o 2D (`localStorage`) e o HD-2D (`SaveStore`) guardam o mesmo texto, e como acrescentar um
  campo sem quebrar saves antigos ([ADR 0006](../adr/0006-formato-de-save-faz1.md)).

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/save.rs](../../src/save.rs) | `SaveError`, `validate_save`, `Game::from_save`, `export_save`, `apply_save` e os leitores `read_*`, testes no fim |
| [src/world/mod.rs](../../src/world/mod.rs) | `pub struct Game`: compare cada campo com o que `export_save` escreve |
| [src/wasm_api.rs](../../src/wasm_api.rs) | `export_save`/`export_save_len`, `alloc_import_buf`/`import_save_buf` (ponte do 2D) |
| [web/save-store.js](../../web/save-store.js) | `createStore(storage)`: perfis, chaves do `localStorage`, migração do save antigo |
| [web/app.js](../../web/app.js) | `saveToBrowser`, `loadFromBrowser`, `playProfile` e os gatilhos de autosave em `boot` |
| [crates/cozy_hd2d/src/persistence.rs](../../crates/cozy_hd2d/src/persistence.rs) | `Backend`, `SaveStore`, índice `HD2D-SLOTS 1`, `.bak`, importação/exportação |
| [crates/cozy_hd2d/src/ui/screens.rs](../../crates/cozy_hd2d/src/ui/screens.rs) | `Autosave`, `autosave_system`, `save_on_close`, `Action::PlaySlot` |
| [tests/progression.mjs](../../tests/progression.mjs), [tests/cooking.mjs](../../tests/cooking.mjs) | saves editados à mão e "saves antigos" sem seções |

## 1. Anatomia de um save

Um save `FAZ1` é texto UTF-8. Cada linha começa com o nome da seção; os campos são separados por
`|`; dentro de um campo composto, `,` separa valores e `:` separa um índice do resto. Um jogo novo
exporta isto (linhas encurtadas com `…`):

```text
FAZ1|1|0|1|0|360|650|0|150|40|40|6|-1|0|1840131
TOOLS|1|1|1|1|1
FISH|0|0|0|0|0|0|0|0
INV|1,1|2,1|3,1|4,1|5,1|6,1|7,1|8,1|10,8|12,4|11,4|63,10|0,0|…   (24 espaços)
NPCS|50,0,0,0,0|50,0,0,0,0|…                                       (9 aldeões)
ANIMALS|1,140,1,1,0|0,140,1,0,0|2,140,1,1,0
PLOTS|356:0,0,0,0,0,0,1|357:0,0,0,0,0,0,4|…                        (só canteiros não vazios)
SKILLS|0|0|0|0|0|0
MINE|1|1|0|<semente>|0|2A02A02A0…                                  (36×26 tiles × 3 dígitos hex)
STRUCTS
HOUSE|0|0
COOK|0|0|0
DECOR
```

O cabeçalho tem **14 campos** depois de `FAZ1`, escritos por `Game::export_save`
([src/save.rs](../../src/save.rs)):

```rust
    pub fn export_save(&self) -> String {
        let g = self;
        let mut out = String::with_capacity(16384);
        let married = g.married_to.map(|v| v as i32).unwrap_or(-1);
        let _ = writeln!(
            out,
            "FAZ1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            g.day,
            g.season as u8,
            g.year,
            g.weather as u8,
            g.minutes as u32,
            g.gold,
            g.pending_shipping_gold,
            g.energy,
            g.water_charges,
            g.max_water,
            g.trough_feed,
            married,
            g.map as u8,
            (g.px as i32) * 10000 + (g.py as i32)
        );
```

| # | Campo | Unidade / codificação | Padrão no import |
|---|---|---|---|
| 1–3 | `day`, `season`, `year` | dia 1..=14; `Season as u8` (0..=3); ano | 1, 0, 1 |
| 4 | `weather` | `Weather as u8` (0 sol, 1 brisa, 2 chuva) | 0 |
| 5 | `minutes` | minutos de jogo **truncados** (360..1560) | 360 |
| 6–7 | `gold`, `pending_shipping_gold` | ouro; o segundo é pago na virada do dia | 650, 0 |
| 8–11 | `energy`, `water_charges`, `max_water`, `trough_feed` | pontos, cargas, porções | 150, 40, 40, 6 |
| 12 | `married` | índice do cônjuge, `-1` = solteiro | −1 |
| 13 | `map` | `MapId as u8` (0..=10) | 0 |
| 14 | posição | `px·10000 + py`, pixels da simulação inteiros | 1360130 |

A posição empacota dois números num só:

```text
packed = trunc(px) · 10000 + trunc(py)          px, py em pixels da simulação (16 por tile)
px = packed / 10000   (divisão inteira)          py = packed % 10000
```

Funciona porque nenhum mapa chega a 10 000 px de altura (o maior, a Vila, tem 34 tiles = 544 px).
O custo é perder a fração: no jogo novo `py = 8,2 × 16 = 131,2` vira `131` e `px = 11,5 × 16 = 184`,
daí o `1840131`. Menos de 1 px de diferença não aparece na tela.

As demais seções usam três formas:

* **Lista posicional** (`TOOLS`, `FISH`, `INV`, `NPCS`, `ANIMALS`): o i-ésimo item é o i-ésimo
  elemento do array no `Game`. `INV` grava os 24 espaços, mesmo vazios (`0,0`).
* **Lista esparsa** (`PLOTS`, `STRUCTS`, `DECOR`): só o que existe. Em `PLOTS`, `idx:` é o índice no
  grid plano da fazenda (`y · FARM_W + x`, [ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md)),
  seguido dos 7 campos de `FarmPlot`.
* **Bloco hexadecimal** (`MINE`): depois de andar, recorde, rochas quebradas, semente e baús, o
  andar atual inteiro, escrito com `write!(out, "{:02X}{:X}", tile, damage.min(15))` — id do tile
  em dois dígitos hexadecimais e dano em um. `2A0` é o tile `0x2A = 42` (`tiles::CAVE_WALL`) sem
  dano; 36 × 26 = 936 tiles dão 2 808 caracteres, a maior linha do save. A semente sozinha não
  bastaria para refazer o andar: as rochas já quebradas mudam o grid.

## 2. Validar, restaurar, aplicar

`validate_save` olha o texto **sem tocar em estado nenhum** e devolve um `SaveError` (que tem
mensagem em português em `SaveError::message`). É barata de propósito: o `SaveStore` do HD-2D a
chama antes de cada gravação.

```rust
pub fn validate_save(data: &str) -> Result<(), SaveError> {
    let data = data.trim_start_matches('\u{feff}');
    if data.trim().is_empty() {
        return Err(SaveError::Empty);
    }
    let header = data.lines().next().unwrap_or("");
    if !header.starts_with("FAZ1|") {
        // "FAZ2|..." é UnsupportedVersion; qualquer outra coisa, NotFaz1.
    }
    // 14 campos numéricos obrigatórios, senão TruncatedHeader; o 15º (opcional) é o número
    // de linhas do arquivo: menos linhas que isso é Truncated (arquivo cortado ao gravar).
    Ok(())
}
```

O `\u{feff}` é o BOM que alguns editores põem no início de arquivos UTF-8: um save editado no Bloco
de Notas continua válido. `Game::from_save` é a **única** porta de leitura (o 2D e o HD-2D a usam):

```rust
    pub fn from_save(data: &str) -> Result<Game, SaveError> {
        validate_save(data)?;
        let mut game = Game::new();
        game.apply_save(data.trim_start_matches('\u{feff}'))?;
        Ok(game)
    }
```

É uma **transação simples**: o estado é montado num `Game::new()` descartável e só sai da função se
tudo deu certo. Quem chama troca o próprio jogo só no `Ok` (`import_save_buf` no 2D,
`SaveStore::load` no HD-2D), então um save corrompido nunca deixa a partida atual pela metade. A
regra de ouro do formato continua: *o que o save não diz fica como em `Game::new()`*.

### A leitura é estrita (e nunca entra em pânico)

`apply_save` faz dois passos:

1. **Agrupa** as linhas pela etiqueta (`FAZ1`, `TOOLS`, `INV`, ...; a lista é `SECTIONS`). Seção
   repetida é erro; etiqueta desconhecida é ignorada (versões futuras podem acrescentar seções).
2. **Aplica** um leitor por seção (`read_header`, `read_inventory`, `read_mine`...) numa **ordem
   fixa**, que não depende da ordem das linhas: `STRUCTS` e `DECOR` consultam os canteiros, por
   isso vêm depois de `PLOTS`.

Cada leitor devolve `Result<(), SaveError>` e usa os mesmos ajudantes: `num::<T>` (número ou
`Corrupt`), `flag` (`"0"`/`"1"`), `subfields` (quantidade exata de sub-valores) e `ensure`
(regra do jogo). Um valor fora do domínio — dia 0, item que não existe, baú da mina fora de um
andar marco, estrutura fora do mapa — vira `SaveError::Corrupt { section, detail }`, que diz em
qual seção e o que está errado. O exemplo canônico de campo opcional no fim continua sendo a XP de
Mineração, que chegou depois das outras três habilidades:

```rust
    fn read_skills(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "SKILLS";
        ensure(f.len() >= 5, S, "faltam campos de habilidade")?;
        let cap = xp_for_level(10);
        for (xp, raw) in self.skill_xp.iter_mut().zip(f).take(3) {
            *xp = num::<u32>(raw, S, "XP ilegível")?.min(cap);
        }
        self.skill_xp[3] = match f.get(5) {
            Some(v) => num::<u32>(v, S, "XP de Mineração ilegível")?.min(cap),
            None => 0,
        };
        ...
```

Repare na diferença entre **recusar** e **limitar**. Um número ilegível é recusado (o arquivo está
danificado); uma XP acima do teto é limitada com `min(cap)`, porque versões antigas do equilíbrio
podiam produzi-la e limitar não tira nada do jogador. A mesma ideia vale para os **reparos**:
cônjuge gravado como "namorando" (AUD-08) vira casado; uma estrutura ou decoração sobre um tile
ocupado volta para a mochila em vez de sumir.

Por que tanto cuidado: a versão anterior (`import_save_unchecked`) lia com `unwrap_or(padrão)` e
fatiava a grade da mina por bytes. Um caractere multibyte (`é`) no lugar de um dígito fazia
`&piece[..2]` cortar um caractere UTF-8 ao meio — pânico. No HD-2D isso fechava o jogo ao **listar**
os espaços de save (AUD-01). O teste `garbage_never_panics_and_always_returns_an_error` corta um
save válido em todas as posições e aplica 400 mutações aleatórias: toda entrada tem de dar `Ok` ou
`Err`, nunca pânico.

Três detalhes que só aparecem lendo com atenção:

1. **Tudo parte de `Game::new()`.** Como o save é aplicado num jogo novo, um save sem `STRUCTS`
   nunca herda o irrigador de outra partida. A exceção são os ovos do galinheiro: `Game::new()`
   põe um ovo inicial, e a seção `EGGS` (nova) começa zerando os ninhos.
2. **Uma decoração sem lugar vira item** com `add_item`, e por isso `INV` é aplicado antes de
   `DECOR` (a ordem de `SECTIONS`).
3. **Saves de versões anteriores do mapa são consertados** em `finish_load`: um canteiro com estado
   que agora está sob cenário novo (`tiles::TREE`, `BERRY_BUSH`, `HAY_BALE`, `BENCH`, `LOG_PILE`,
   `SCARECROW`) volta a ser `GRASS`; `update_npc_schedules` reposiciona aldeões e animais; e quem
   não tem vara de pesca (saves de antes da pesca) ganha uma, se couber na mochila.

## 3. O que é salvo e o que não é

Compare `pub struct Game` ([src/world/mod.rs](../../src/world/mod.rs)) com `export_save`. Ficam de
fora o estado **transitório** (reconstruído a partir do resto) e alguns estados de jogo:

| Fica de fora | Como volta ao carregar | Efeito para o jogador |
|---|---|---|
| `fishing: FishingState` (modo, boia, barra) | `FishingMode::Idle` de `Game::new()` | uma pesca em andamento é perdida |
| `traffic` (passagem compartilhada, `src/traffic.rs`) | padrão vazio | nenhum |
| posições de aldeões e animais | agenda por hora/clima (`update_npc_schedules`, `sync_animal_locations`) | personagens "reaparecem" no lugar da agenda |
| nomes dos animais | `animal_name(kind, n)`, a mesma rotação da compra | "Cocó" continua "Cocó" |
| `petted_today` dos animais | `false` | recarregar permite outro carinho no mesmo dia |
| `farm_tiles`, `town_tiles`, `indoor_tiles`… | `build_maps`, depois `STRUCTS`/`DECOR` | nenhum |
| `rng`, `tick_count`, partículas, toast, diálogo, loja aberta | valores de `Game::new()` | a sequência aleatória recomeça do mesmo ponto |
| `last_shipped_gold`, `total_earned`, `max_energy` | valores iniciais (`max_energy` nunca muda hoje) | estatísticas de ganho zeram |

Nada disso é erro de formato: é uma decisão do que vale guardar. Mas cada linha é uma regra de jogo
implícita — se o carinho diário precisar ser "à prova de recarga", o campo tem de entrar no save.

## 4. Testes de ida e volta: a prova de compatibilidade

O teste `round_trip_restores_every_persistent_field`, no fim de [src/save.rs](../../src/save.rs),
altera campos de várias seções, exporta, restaura e compara:

```rust
        let text = g.export_save();
        let back = Game::from_save(&text).expect("valid save");
        assert_eq!(back.export_save(), text, "export(import(x)) must be stable");
        assert_eq!(back.map, MapId::Barn);
        assert_eq!(back.gold, 4321);
        assert_eq!(back.tool_levels, [2, 3, 1, 4, 1]);
        assert_eq!(back.mine_deepest, 35);
        assert_eq!(back.npcs[0].points, 512);
        assert_eq!(back.farm_plots[20 * FARM_W + 20].crop, 3);
```

A primeira asserção é a mais forte:

```text
E = export_save,  I = from_save
E(I(E(g))) == E(g)      para todo g construído no teste
```

Um campo novo no export que o import esqueça muda o texto reexportado e quebra o teste. As
asserções seguintes conferem que cada valor chegou ao campo certo (a igualdade de textos não pegaria
dois campos trocados *da mesma maneira* nos dois lados). `every_map_round_trips_including_the_mine`
percorre os 11 mapas, inclusive o andar 17 da mina. **Saves de versões antigas** são cobertos pelos
testes Node do 2D, que removem seções de um save atual
([tests/progression.mjs](../../tests/progression.mjs)):

```js
game.init_game();
load(original.split("\n").filter((line) => !line.startsWith("SKILLS|") && !line.startsWith("STRUCTS|")).join("\n"));
assert.equal(ui().skills[0].xp, 0, "save antigo deve carregar com progressão inicial");
assert.equal(ui().skills[3].xp, 0, "save antigo deve iniciar Mineração no nível 1");
```

O mesmo arquivo grava a linha de antes da Mineração, `"SKILLS|150|0|0|2|0"`, e confere o nível 3.

## 5. Persistência no jogo 2D: `web/save-store.js`

O 2D guarda o texto no `localStorage`, com até três perfis (`SLOT_LIMIT = 3`):

| Chave | Conteúdo |
|---|---|
| `fazendinha_profiles_v2` | índice JSON: `{ active, profiles: [{ id, name, updatedAt, slot }] }` |
| `fazendinha_profile_save_v2_<id>` | o texto `FAZ1` do perfil |
| `fazendinha_vale_verde_save_v1` | save único da versão antiga; `init()` o migra para o primeiro perfil |

`createStore(storage)` recebe o armazenamento como parâmetro (injeção de dependência):
`window.localStorage` no navegador, uma `MemoryStorage` em `tests/save-store.mjs`. A única validação,
em `save(text)`, é `text.startsWith("FAZ1|")`. O texto cruza a fronteira JS ↔ WASM como par
(ponteiro, tamanho): `export_save`/`export_save_len` para salvar, `alloc_import_buf` +
`import_save_buf` para carregar ([14-WEBASSEMBLY](14-WEBASSEMBLY.md)). `import_save_buf` chama
`from_save` e só troca o jogo global se a leitura der certo; se falhar, devolve 0 e
`loadFromBrowser` devolve `false` (quem chama mostra o erro e não segue com um jogo novo por cima
do save). O autosave são três gatilhos em `boot`: `pagehide`,
`visibilitychange` com a aba oculta e um `setInterval` de 20 000 ms. Não há `.bak` no 2D.

## 6. Persistência no HD-2D: `SaveStore`

O HD-2D guarda **o mesmo texto**, produzido por `Game::export_save` sobre o `Game` que está dentro
de `SimResource` ([ADR 0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md)). `SaveStore` é um
`Resource` do Bevy com um armazenamento chave/valor por trás; o `#[cfg(...)]` tira do binário a
variante que não existe na plataforma (no `.wasm` não há sistema de arquivos):

```rust
enum Backend {
    Memory(std::collections::HashMap<String, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Files(std::path::PathBuf),
    #[cfg(target_arch = "wasm32")]
    Browser,
}
```

| Backend | Onde | Quem usa |
|---|---|---|
| `Files(dir)` | `%APPDATA%\FazendinhaValeVerde\hd2d` (`default_save_dir`), ou `--save-dir` | executável desktop |
| `Browser` | `localStorage` com prefixo `fazendinha_hd2d_v1:` | build WebGPU |
| `Memory` | `HashMap` em RAM | testes, `--showcase`, captura, benchmark |

**Índice de slots.** As chaves são `index` (texto `HD2D-SLOTS 1`, uma linha `active <id>` e uma
linha `slot|id|updated_at|nome` por perfil) e `save_<id>`. `clean_name` remove `|` e caracteres de
controle do nome, porque o índice usa `|` como separador; `Index::parse_checked` descarta linhas com
slot fora de 0..3, id inválido, ou slot ou id repetido.

**Gravação atômica com `.bak`.** No desktop, `Backend::set` nunca escreve por cima do arquivo bom:

```rust
            Backend::Files(dir) => {
                std::fs::create_dir_all(&*dir).map_err(|e| format!("Não foi possível criar a pasta de saves {}: {e}", dir.display()))?;
                let path = dir.join(format!("{key}.txt"));
                let tmp = dir.join(format!("{key}.tmp"));
                std::fs::write(&tmp, value).map_err(|e| format!("Não foi possível gravar o save: {e}"))?;
                if keep_backup && path.exists() {
                    let _ = std::fs::copy(&path, dir.join(format!("{key}.bak")));
                }
                std::fs::rename(&tmp, &path).map_err(|e| format!("Não foi possível concluir o save: {e}"))
            }
```

Se o processo morrer durante o `write`, só o `.tmp` fica pela metade; o `.txt` anterior continua
inteiro, e o `rename` troca o arquivo de uma vez. Na leitura, `SaveStore::load` recorre ao `.bak`
quando o principal não passa em `Game::from_save`:

```rust
        match Game::from_save(&text) {
            Ok(game) => Ok(Some(game)),
            Err(err) => match self.backend.get_backup(&key).map(|b| Game::from_save(&b)) {
                Some(Ok(game)) => Ok(Some(game)),
                _ => Err(format!("{} O espaço pode ser apagado para recomeçar.", err.message())),
            },
        }
```

O índice também tem `.bak`, mas `reload_index` só o usa se o principal faltar ou for ilegível: um
índice válido e vazio (a última fazenda foi apagada) não pode "ressuscitar" fazendas. Os testes
`corrupt_save_falls_back_to_backup_and_reports_errors` e `file_backend_writes_atomically_with_backup`
cobrem os dois casos. E `SaveStore::save` passa o próprio texto por `validate_save` antes de gravar.

**Autosave.** `autosave_system` ([ui/screens.rs](../../crates/cozy_hd2d/src/ui/screens.rs)) grava
quando o dia muda, quando `autosave.timer` passa de 20 s de jogo e quando uma ação da UI liga
`autosave.request` (cozinhar, desbloquear um nó, fabricar, comprar decoração, reformar a casa, usar
o elevador). `save_on_close` grava quando a janela do desktop fecha, e trocar de save ou voltar ao
menu grava antes. No navegador, com a aba oculta o laço do Bevy não roda; por isso o jogo
**prepara** a cada 1 s as gravações que `save_active` faria (`stage_exit_save`, num
`thread_local!`) e a página as grava em `pagehide`/`visibilitychange` chamando
`hd2d_flush_exit_save()` (D-13). Toda mudança nos slots chama `discard_staged_exit_save()` antes.

**Importação e exportação explícitas** (D-06). O HD-2D nunca escreve nas chaves do 2D:
`import_legacy` lê `fazendinha_profiles_v2` com um parser mínimo (`parse_legacy_profiles`, sem
dependência de JSON) e **copia** cada save via `import_text`, que valida com `from_save`, escolhe um
slot livre e um nome único ("Nome 2") e restaura o perfil ativo. No desktop, `.faz`/`.txt` em
`importar/` são importados e movidos para `importados/`, e `export` grava
`exportados/<nome>-<segundos>.faz`; no navegador, exportar é um download (`Blob` + `<a>`) e
importar usa um `<input type=file>` lido fora do laço e entregue por uma fila
(`queue_picked_save`/`take_picked_saves`, D-19).

## 7. Como acrescentar um campo novo com segurança

A receita do [ADR 0006](../adr/0006-formato-de-save-faz1.md), no código deste capítulo:

1. **Escolha o lugar:** **no fim** da linha (ou de cada entrada) de uma seção existente, ou numa
   **seção nova**. Nunca insira no meio nem reaproveite um campo: o formato é posicional.
2. **Exporte** com `write!`/`writeln!` depois do último campo atual.
3. **Importe sem exigir o campo:** no leitor da seção, leia com `f.get(i)` e trate `None` como o
   padrão de `Game::new()`, como `skill_xp[3]`; se o campo existir, leia com `num::<T>` (ilegível
   é erro, não padrão).
4. **Decida entre recusar e limitar:** valor impossível (id que não existe) é `Corrupt`; valor
   apenas grande demais (XP acima do teto) é limitado com `min`/`clamp`. O save é texto que o
   jogador pode editar.
5. **Confira o parser da entrada.** `subfields(raw, n, ...)` exige **exatamente** `n` valores numa
   entrada composta: um valor a mais numa entrada de `STRUCTS` faria esta versão (e as antigas)
   recusarem o save. Para dados novos por entrada, prefira uma seção nova (como `EGGS`).
6. **Teste:** inclua o campo em `round_trip_restores_every_persistent_field` e escreva um teste com
   a linha antiga, sem o campo, esperando o padrão.
7. **Ids estáveis:** se o valor for um id (tile, item, `kind`), a numeração não pode mudar depois
   ([ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md)).

## Armadilhas e decisões

* **Por que texto e sem `serde`?** A crate raiz não tem dependências e compila para WASM sem cola
  gerada; o texto é editável à mão. O preço é um parser manual longo, com uma função por seção
  ([ADR 0006](../adr/0006-formato-de-save-faz1.md)).
* **Rebaixar versão perde dados.** Uma versão antiga ignora o que não conhece e, ao salvar, escreve
  só o que conhece: abrir um save novo num build velho e salvar apaga o campo novo.
* **Não há escape de texto.** `|`, `,`, `:` e quebra de linha são estrutura. Nenhum campo do `FAZ1`
  é texto livre hoje (o nome da fazenda mora no índice de perfis, não no save).
* **2D e HD-2D validam igual.** Os dois passam por `from_save` (o 2D via `import_save_buf`); o JS
  do 2D só confere o prefixo `FAZ1|` antes de copiar o texto para o WASM.
* **Save inválido nunca é apagado.** O HD-2D tenta o `.bak`, guarda o texto danificado em
  `<chave>.corrupt` e mostra o problema no espaço do menu; os outros espaços continuam abrindo.
* **`.bak` não é histórico:** é só a versão anterior; o backup de longo prazo é a exportação.

## Exercícios (opcionais)

1. **Pesca não é salva.** Em `src/save.rs`, teste `round_trip_restores_every_persistent_field`,
   ponha `g.fishing.mode = FishingMode::Reeling;` antes do `export_save` e
   `assert_eq!(back.fishing.mode, FishingMode::Reeling);` no fim. Rode `cargo test --lib save`:
   espere a falha (o modo volta `Idle`). Desfaça apagando as duas linhas.
2. **O guarda que mantém saves antigos.** Em `read_skills` (`src/save.rs`), troque
   `ensure(f.len() >= 5, ...)` por `>= 6`. Rode `npm run build` e `node tests/progression.mjs`:
   a linha antiga `SKILLS|150|0|0|2|0` (sem a XP de Mineração) faz o save inteiro ser recusado e a
   asserção de nível 3 falha. Desfaça voltando para `>= 5` e rode `npm run build` de novo (o
   `web/fazendinha.wasm` é versionado: não deixe a versão do exercício para trás).
3. **Editar um save à mão.** Em `crates/cozy_hd2d`, rode
   `cargo run --release -- --save-dir C:\temp\faz-saves`, crie uma fazenda e feche. Em
   `save_<id>.txt`, troque o 6º campo do cabeçalho (ouro) por `99999` e carregue: o ouro muda.
   Desfaça apagando a pasta.
4. **O `.bak` em ação.** Na mesma pasta, jogue mais de 20 s (o autosave grava de novo e cria
   `save_<id>.bak`) e feche. Troque o conteúdo de `save_<id>.txt` por `lixo` e carregue: volta a
   versão do `.bak`. Feche o jogo (ele grava ao fechar), escreva `lixo` nos dois arquivos e abra: o
   slot aparece como corrompido e carregar mostra a mensagem de `SaveError::NotFaz1`. Desfaça
   apagando a pasta.

## Próxima leitura

[14-WEBASSEMBLY](14-WEBASSEMBLY.md): como o texto do save (e todo o resto) atravessa a fronteira
entre Rust e JavaScript, e o que muda quando o mesmo código roda no Bevy com WebGPU.
