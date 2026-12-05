use serde_json::json;

pub async fn set_hypesquad_house(user_token: &str, house_name: &str) -> (bool, String) {
    let house_id = match house_id(house_name) {
        Some(id) => id,
        None => return (false, crate::tr!("joker-house-invalid").to_owned()),
    };

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return (
                false,
                crate::tr!("joker-api-client-error", error = e.to_string()),
            );
        }
    };

    let url = "https://discord.com/api/v9/hypesquad/online";
    let result = if house_id == 0 {
        let r = client
            .post(url)
            .header("Authorization", user_token)
            .json(&json!({}))
            .send()
            .await;
        let ok = r
            .as_ref()
            .map(|r| matches!(r.status().as_u16(), 200 | 204))
            .unwrap_or(false);
        if !ok {
            let r2 = client
                .delete(url)
                .header("Authorization", user_token)
                .send()
                .await;
            r2.as_ref()
                .map(|r| matches!(r.status().as_u16(), 200 | 204))
                .unwrap_or(false)
        } else {
            true
        }
    } else {
        let r = client
            .post(url)
            .header("Authorization", user_token)
            .json(&request_payload(house_id))
            .send()
            .await;
        r.as_ref()
            .map(|r| matches!(r.status().as_u16(), 200 | 204))
            .unwrap_or(false)
    };

    if result {
        let msg = if house_id == 0 {
            crate::tr!("joker-house-left").to_owned()
        } else {
            crate::tr!("joker-house-assigned", house = capitalize(house_name))
        };
        (true, msg)
    } else {
        (false, crate::tr!("joker-token-rejected").to_owned())
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}

fn house_id(name: &str) -> Option<u32> {
    match name.to_ascii_lowercase().as_str() {
        "bravery" => Some(1),
        "brilliance" => Some(2),
        "balance" => Some(3),
        "leave" => Some(0),
        _ => None,
    }
}

fn request_payload(id: u32) -> serde_json::Value {
    if id == 0 {
        json!({})
    } else {
        json!({"house_id": id})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hypesquad_request_payloads_match_house_selection() {
        assert_eq!(house_id("bravery"), Some(1));
        assert_eq!(house_id("BRILLIANCE"), Some(2));
        assert_eq!(house_id("balance"), Some(3));
        assert_eq!(house_id("leave"), Some(0));
        assert_eq!(house_id("unknown"), None);
        assert_eq!(request_payload(2), json!({"house_id": 2}));
        assert_eq!(request_payload(0), json!({}));
    }
}
