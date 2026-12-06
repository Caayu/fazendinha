//! Aparência (`Look`) dos aldeões de Vale Verde, montada sobre o mesmo humanoide em camadas do
//! fazendeiro.
//!
//! As cores de pele, cabelo, roupa e detalhe vêm da definição de cada aldeão na simulação
//! (`fazendinha_wasm::npcs::NPCS`, no núcleo `src/npcs.rs`, a fonte da verdade compartilhada com
//! o frontend 2D); este arquivo só acrescenta o que é exclusivo do app HD-2D: a *silhueta*
//! (corte de cabelo, chapéu, porte, altura, avental, barba), que é o que distingue cada um à
//! primeira vista num sprite pequeno.
//!
//! Chamado por `actors.rs` (uma vez por aldeão, guardado em `SpriteAssets::npc_looks`) e por
//! `export_sheets` em `mod.rs`.

use fazendinha_wasm::npcs::{NPCS, NPC_COUNT};

use super::humanoid::{Bottom, HairStyle, Hat, Look};

/// `Look` padrão de um aldeão a partir da sua definição na simulação.
///
/// As cores do núcleo vêm como `0xAARRGGBB`; `& 0xFF_FFFF` descarta o byte de alfa e deixa o
/// `0xRRGGBB` que `Ramp::new` espera. A cor de destaque (`accent_color`) vira a fita do chapéu
/// (também usada no elástico do rabo de cavalo). O resto é um padrão neutro: cabelo arrumado,
/// sem chapéu, calça cinza-escura, botas marrons. `id` fora da faixa usa o último aldeão em vez
/// de entrar em pânico.
fn base(id: usize) -> Look {
    let d = &NPCS[id.min(NPC_COUNT - 1)];
    Look {
        skin: d.skin_color & 0xFF_FFFF,
        hair: d.hair_color & 0xFF_FFFF,
        eyes: 0x2E2438,
        hair_style: HairStyle::Neat,
        hat: Hat::None,
        hat_color: 0,
        hat_band: d.accent_color & 0xFF_FFFF,
        shirt: d.outfit_color & 0xFF_FFFF,
        rolled_sleeves: false,
        bottom: Bottom::Pants,
        bottom_color: 0x4A4A5A,
        apron: None,
        boots: 0x5A3A2A,
        scarf: None,
        beard: None,
        lashes: false,
        build: 1.0,
        height: 0.0,
        glasses: false,
        bag_strap: None,
    }
}

/// Aparência do aldeão `id` (índice em `NPCS`).
///
/// Parte de `base` e ajusta a silhueta pelo **nome** do aldeão (não pelo índice), então
/// reordenar `NPCS` no núcleo não troca as roupas de ninguém; um nome desconhecido fica com o
/// visual padrão. `build` (largura dos ombros) e `height` (px a mais ou a menos) variam o porte:
/// de Popuri, a mais baixa (-2,5 px, 0,86), a Doug, o mais largo (1,16).
pub fn npc_look(id: usize) -> Look {
    let mut l = base(id);
    match NPCS[id.min(NPC_COUNT - 1)].name {
        "Karen" => {
            // Filha do dono da venda: cabelo longo dourado, blusa ameixa, saia escura e botinas.
            l.hair_style = HairStyle::Long;
            l.bottom = Bottom::Skirt;
            l.bottom_color = 0x393457;
            l.boots = 0x4A2E3A;
            l.lashes = true;
            l.build = 0.9;
            l.height = 1.0;
        }
        "Ann" => {
            // Cozinheira da estalagem: rabo de cavalo alto, camisa azul arregaçada, avental
            // mostarda; a `hat_band` creme pinta o elástico do rabo de cavalo.
            l.hair_style = HairStyle::Ponytail;
            l.shirt = 0x3E6CB5;
            l.rolled_sleeves = true;
            l.apron = Some(0xD99B26);
            l.bottom_color = 0x6A4A3A;
            l.hat_band = 0xF4E8D1;
            l.lashes = true;
            l.build = 0.92;
            l.height = -1.0;
        }
        "Popuri" => {
            // Menina das flores: chanel rosa, vestido rosa com jardineira branca; a mais baixa.
            l.hair_style = HairStyle::Bob;
            l.bottom = Bottom::Dress;
            l.bottom_color = 0xE84A7F;
            l.apron = Some(0xFFF3F6);
            l.boots = 0x9A4A5A;
            l.lashes = true;
            l.build = 0.86;
            l.height = -2.5;
        }
        "Cliff" => {
            // Viajante: rabo baixo, túnica verde, alça de bolsa cruzando o peito; o mais alto.
            l.hair_style = HairStyle::LowTail;
            l.bag_strap = Some(0xC79D63);
            l.bottom_color = 0x5A4632;
            l.boots = 0x6A4A2E;
            l.height = 2.0;
        }
        "Gray" => {
            // Aprendiz do ferreiro: boné de trabalho, jaqueta azul, calça encardida.
            l.hat = Hat::Cap;
            l.hat_color = 0x3D5278;
            l.hat_band = 0xCC3E3E;
            l.bottom_color = 0x45454F;
            l.rolled_sleeves = true;
            l.height = 1.0;
        }
        "Jeff" => {
            // Dono da loja de sementes: cabelo arrumado, camisa verde, avental creme, oculinhos.
            l.apron = Some(0xF4E8D1);
            l.bottom_color = 0x5A4A3A;
            l.glasses = true;
            l.build = 1.04;
        }
        "Barley" => {
            // Rancheiro idoso: cabelo e barba brancos, colete marrom, lenço mostarda.
            l.hair_style = HairStyle::Balding;
            l.beard = Some(0xD9DCE0);
            l.scarf = Some(0xE6C15A);
            l.bottom_color = 0x5E4A3A;
            l.build = 1.06;
            l.height = -1.5;
        }
        "Saibara" => {
            // Mestre ferreiro: barba grisalha, camisa escura, avental de couro ferrugem; largo e
            // baixo.
            l.hair_style = HairStyle::Balding;
            l.beard = Some(0xC8CCD4);
            l.apron = Some(0xB85233);
            l.rolled_sleeves = true;
            l.bottom_color = 0x3E3A44;
            l.build = 1.12;
            l.height = -2.0;
        }
        "Doug" => {
            // Dono da estalagem: camisa vermelha, avental branco, barba castanha; o porte mais
            // largo.
            l.beard = Some(0x8F4B2B);
            l.apron = Some(0xF5EFE6);
            l.rolled_sleeves = true;
            l.bottom_color = 0x4E3E34;
            l.build = 1.16;
            l.height = 1.0;
        }
        _ => {}
    }
    l
}
