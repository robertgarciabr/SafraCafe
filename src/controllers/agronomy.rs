use crate::models::users::Session;
use axum::http::StatusCode;
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;

use crate::dtos::agronomy::{
    AdubacaoParcela, AdubacaoRequest, AdubacaoResponse, CalagemRequest, CalagemResponse,
};

/// Cálculo de Calagem segundo manual Incaper / SBCS
/// NC (t/ha) = ((V2 - V1) * T) / PRNT
pub fn calculate_calagem_core(req: &CalagemRequest) -> Result<CalagemResponse> {
    if req.v1_percent < 0.0 || req.v1_percent > 100.0 {
        return Err(Error::BadRequest(
            "A saturação por bases atual (V1) deve estar entre 0% e 100%".into(),
        ));
    }
    if req.ctc_t <= 0.0 {
        return Err(Error::BadRequest(
            "A CTC a pH 7 (T) deve ser maior que zero".into(),
        ));
    }

    let prnt = req.prnt_percent.unwrap_or(85.0);
    if prnt <= 0.0 || prnt > 150.0 {
        return Err(Error::BadRequest(
            "O PRNT do calcário deve estar entre 1% e 150%".into(),
        ));
    }

    let target_v2 = req.target_v2_percent.unwrap_or(60.0);
    if target_v2 <= 0.0 || target_v2 > 100.0 {
        return Err(Error::BadRequest(
            "A meta de saturação por bases (V2) deve estar entre 1% e 100%".into(),
        ));
    }

    let nc_raw = if target_v2 > req.v1_percent {
        ((target_v2 - req.v1_percent) * req.ctc_t) / prnt
    } else {
        0.0
    };

    let nc_tons_per_ha = (nc_raw * 100.0).round() / 100.0;
    let bags_50kg_per_ha = ((nc_tons_per_ha * 1000.0) / 50.0).round() as u32;

    let total_tons_area = req
        .area_ha
        .filter(|&a| a > 0.0)
        .map(|a| ((nc_tons_per_ha * a) * 100.0).round() / 100.0);

    let recommendation = if nc_tons_per_ha <= 0.0 {
        "O solo já apresenta saturação por bases adequada para a cafeicultura (V% >= meta). Não há necessidade imediata de calagem.".to_string()
    } else if nc_tons_per_ha > 5.0 {
        format!(
            "Necessidade elevada de {:.2} t/ha. Recomenda-se parcelar a aplicação em duas vezes (metade antes da aração/subsolagem e metade após gradagem) para evitar supercalagem superficial.",
            nc_tons_per_ha
        )
    } else {
        format!(
            "Aplicar {:.2} t/ha ({:.0} sacas de 50kg/ha) distribuído a lanço uniformemente e incorporado na entrelinha ou sob a projeção da saia do cafeeiro.",
            nc_tons_per_ha, bags_50kg_per_ha
        )
    };

    Ok(CalagemResponse {
        nc_tons_per_ha,
        bags_50kg_per_ha,
        total_tons_area,
        recommendation,
    })
}

/// Estimativa de adubação N-P-K por produtividade esperada (Recomendações técnicas ES / Caparaó)
pub fn calculate_adubacao_core(req: &AdubacaoRequest) -> Result<AdubacaoResponse> {
    if req.expected_bags_ha <= 0.0 {
        return Err(Error::BadRequest(
            "A produtividade esperada deve ser maior que zero sacas/ha".into(),
        ));
    }

    let is_conilon = req.coffee_type.to_lowercase().contains("conilon");
    let bags = req.expected_bags_ha;

    // Regras de extração agronômica (kg de nutriente por saca produzida + manutenção vegetativa):
    // Conilon: ~4.5 a 5.5 kg N/saca, ~1.0 a 1.2 kg P2O5/saca, ~4.5 a 5.0 kg K2O/saca
    // Arábica: ~4.0 a 4.8 kg N/saca, ~0.8 a 1.0 kg P2O5/saca, ~4.0 a 4.5 kg K2O/saca
    let (n_factor, p_factor, k_factor) = if is_conilon {
        (5.0, 1.1, 4.8)
    } else {
        (4.4, 0.9, 4.2)
    };

    // Ajustes com base em teor de solo se informado
    let p_adjust = match req.p_soil_mg_dm3 {
        Some(p) if p < 10.0 => 1.3, // Baixo: incrementa fósforo
        Some(p) if p > 30.0 => 0.7, // Alto: reduz fósforo
        _ => 1.0,
    };

    let k_adjust = match req.k_soil_mg_dm3 {
        Some(k) if k < 60.0 => 1.2,  // Baixo
        Some(k) if k > 150.0 => 0.8, // Alto
        _ => 1.0,
    };

    let total_n = (bags * n_factor).round();
    let total_p2o5 = (bags * p_factor * p_adjust).round();
    let total_k2o = (bags * k_factor * k_adjust).round();

    // Divisão em 4 parcelas agronômicas estratégicas durante o período de chuvas (Outubro a Março)
    let splits = vec![
        AdubacaoParcela {
            period: "1ª Parcela (Out/Nov - Florada & Pegamento)".into(),
            n_kg: (total_n * 0.25).round(),
            p2o5_kg: total_p2o5, // Fósforo aplicado integralmente no início das chuvas
            k2o_kg: (total_k2o * 0.20).round(),
            obs: "Início do período vegetativo e pegamento dos chumbinhos. Aplicar com solo úmido."
                .into(),
        },
        AdubacaoParcela {
            period: "2ª Parcela (Dezembro - Expansão dos Frutos)".into(),
            n_kg: (total_n * 0.30).round(),
            p2o5_kg: 0.0,
            k2o_kg: (total_k2o * 0.30).round(),
            obs: "Fase de rápida expansão e alta demanda hídrica e nutricional.".into(),
        },
        AdubacaoParcela {
            period: "3ª Parcela (Jan/Fev - Granação dos Frutos)".into(),
            n_kg: (total_n * 0.30).round(),
            p2o5_kg: 0.0,
            k2o_kg: (total_k2o * 0.35).round(),
            obs: "Pico de demanda por Potássio (K) para enchimento de grãos e densidade da saca."
                .into(),
        },
        AdubacaoParcela {
            period: "4ª Parcela (Março - Maturação)".into(),
            n_kg: (total_n * 0.15).round(),
            p2o5_kg: 0.0,
            k2o_kg: (total_k2o * 0.15).round(),
            obs: "Finalização da safra e reserva nutricional para o próximo ciclo.".into(),
        },
    ];

    let advice = if is_conilon {
        "Café Conilon responde vigorosamente ao parcelamento de Nitrogênio e Potássio. Em lavouras irrigadas por gotejamento/fertirrigação, recomenda-se fracionar em até 8 a 12 aplicações semanais.".into()
    } else {
        "Café Arábica de montanha exige atenção especial ao equilíbrio N:K no período de granação (Jan/Fev) para evitar a seca de ponteiros e preservar a qualidade de bebida especial.".into()
    };

    Ok(AdubacaoResponse {
        coffee_type: if is_conilon {
            "Café Conilon"
        } else {
            "Café Arábica"
        }
        .into(),
        expected_bags_ha: bags,
        total_n_kg_ha: total_n,
        total_p2o5_kg_ha: total_p2o5,
        total_k2o_kg_ha: total_k2o,
        splits,
        agronomic_advice: advice,
    })
}

// ─── Controladores HTTP ───────────────────────────────────────────────────────

/// POST /api/agronomy/calagem
pub async fn calculate_calagem(
    _auth: Session,
    Json(params): Json<CalagemRequest>,
) -> Result<Response> {
    let res = calculate_calagem_core(&params)?;
    Ok((StatusCode::OK, Json(res)).into_response())
}

/// POST /api/agronomy/adubacao
pub async fn calculate_adubacao(
    _auth: Session,
    Json(params): Json<AdubacaoRequest>,
) -> Result<Response> {
    let res = calculate_adubacao_core(&params)?;
    Ok((StatusCode::OK, Json(res)).into_response())
}

/// GET /agronomy (Interface Tera HTML)
pub async fn index_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "agronomy/index.html", serde_json::json!({}))
}

pub fn routes() -> Routes {
    Routes::new()
        .add("/agronomy", get(index_view))
        .add("/api/agronomy/calagem", post(calculate_calagem))
        .add("/api/agronomy/adubacao", post(calculate_adubacao))
}
