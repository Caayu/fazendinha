# ADR 0003 · O `Update` do HD-2D é uma cadeia serial explícita

**Status:** aceito.

## Contexto

Em `crates/cozy_hd2d/src/main.rs` todo o schedule `Update` é registrado como uma tupla de grupos,
cada grupo encadeado com `.chain()` e a tupla inteira também encadeada:

```rust
.add_systems(
    Update,
    (
        (drive_warmup, record_frame_time, ui_scale_system, ui_pointer_system, ui_scroll_system, menu_keys, apply_actions, import_picked_saves).chain(),
        (recorder::drive_recorder, update_hover, gameplay_input, step_simulation, autosave_system, save_on_close).chain(),
        manage_scene,
        (sync_player, animate_player, update_fx_particles, sync_reticle, sync_npcs, sync_animals, sync_plots, sync_splat, sync_placed, sync_coop_eggs, sync_mine_props, sync_meadow, sync_critters, sync_fishing, sync_weather).chain(),
        (update_camera, animate_scene_fx, update_lighting, ambience::update_ambience, update_audio).chain(),
        (update_hud, update_fishing_widget, refresh_overlay, soak_probe, drive_automation, drive_journey, recorder::capture_recorder).chain(),
    )
        .chain(),
)
```

O executor do Bevy, por padrão, roda em paralelo sistemas cujos acessos não conflitam e ordena os
demais de forma não determinística. `.chain()` impõe a ordem exata da lista.

## Problema

A correção do jogo depende de ordem: a UI precisa marcar o clique como consumido **antes** de a
entrada do mundo lê-lo; o passo da simulação precisa rodar **antes** de os `sync_*` lerem o
resultado; a câmera precisa seguir o jogador **depois** de ele ser posicionado. Com ordem
implícita, isso viraria uma rede de `.before/.after` frágil — ou bugs intermitentes de um quadro.

## Alternativas consideradas

1. **Ordem implícita + `.before/.after` pontuais**: máximo paralelismo, mas a ordem real fica
   espalhada e difícil de auditar.
2. **`SystemSet`s nomeados** (`Input`, `Simulate`, `Sync`, `Present`) com `configure_sets(...).chain()`
   e paralelismo dentro de cada conjunto. Mais idiomático em projetos grandes, mas permite
   reordenações dentro do conjunto que hoje não existem.
3. **Cadeia serial explícita** (escolhida).

## Decisão

Manter a cadeia serial. Ela é a documentação executável do quadro (UI → mundo → cena →
sincronização → apresentação → automação), descrita também em
`docs/hd2d-full-world/ARCHITECTURE.md`, seção "Fluxo de um quadro".

## Justificativa

* Quase todos os sistemas acessam `SimResource` (ADR 0002); o ganho de paralelismo entre eles
  seria pequeno de qualquer forma.
* No navegador, o Bevy roda single-threaded; a ordem explícita não custa nada lá.
* Reestruturar o schedule exigiria revalidação em execução (jornadas, captura) — fora do escopo de
  uma tarefa de organização.

## Consequências positivas

* Ordem determinística e legível; bugs de "um quadro atrasado" ficam improváveis.
* Fácil inserir um sistema no ponto certo.

## Consequências negativas

* Sistemas independentes (por exemplo `update_audio` e `update_lighting`) não rodam em paralelo no
  desktop. O custo disso **não foi medido**.
* A tupla é longa; o Bevy limita o tamanho de tuplas de sistemas, o que já obriga a agrupar.

## Quando reconsiderar

* Se medições (`--benchmark`, `docs/hd2d-full-world/PERFORMANCE.md`) mostrarem tempo de CPU
  relevante em sistemas que poderiam rodar em paralelo.
* Se o número de sistemas crescer a ponto de a lista deixar de ser legível: aí migrar para
  `SystemSet`s nomeados encadeados entre si, mantendo a mesma ordem entre conjuntos e validando
  com a jornada.
