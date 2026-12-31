//! Narrow Graph appointment transport. It cannot follow a server-provided
//! URL. The caller supplies the verified calendar and an immutable event ID.
use super::super::{events::Occurrence, graph};
use anyhow::{ensure, Result};
use reqwest::{
    blocking::{Client, Request, Response},
    Method, StatusCode,
};
use serde_json::Value;
use url::Url;

#[derive(Debug, thiserror::Error)]
#[error("Outlook changed or rejected an appointment. Review pending Outlook changes in Settings.")]
pub(super) struct Review;

pub(super) struct Writer<'a, F> {
    pub http: &'a Client,
    pub token: &'a str,
    pub calendar: &'a str,
    pub execute: F,
}

impl<F: FnMut(Request) -> Result<Response>> Writer<'_, F> {
    fn request(
        &self,
        method: Method,
        event: Option<&str>,
    ) -> Result<reqwest::blocking::RequestBuilder> {
        let mut url = Url::parse("https://graph.microsoft.com/v1.0/me/calendars")?;
        for part in [Some(self.calendar), event].into_iter().flatten() {
            ensure!(
                !matches!(part, "" | "." | "..") && !part.chars().any(char::is_control),
                Review
            );
        }
        {
            let mut path = url.path_segments_mut().unwrap();
            path.push(self.calendar).push("events");
            if let Some(uid) = event {
                path.push(uid);
            }
        }
        if method == Method::GET {
            url.query_pairs_mut()
                .append_pair("$select", graph::EDIT_FIELDS);
        }
        Ok(self
            .http
            .request(method, url)
            .bearer_auth(self.token)
            .header("Prefer", r#"outlook.timezone="UTC", IdType="ImmutableId""#))
    }

    fn run(&mut self, builder: reqwest::blocking::RequestBuilder) -> Result<Response> {
        let response = (self.execute)(builder.build().map_err(|_| Review)?)?;
        match response.status() {
            StatusCode::CONFLICT
            | StatusCode::PRECONDITION_FAILED
            | StatusCode::BAD_REQUEST
            | StatusCode::UNPROCESSABLE_ENTITY => Err(Review.into()),
            _ => Ok(response),
        }
    }

    pub fn current(&mut self, uid: &str) -> Result<Option<Occurrence>> {
        let response = self.run(self.request(Method::GET, Some(uid))?)?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let item: Occurrence = graph::decode(&graph::read_response(response, StatusCode::OK)?)?;
        ensure!(item.id == uid, Review);
        Ok(Some(item))
    }

    pub fn create(&mut self, tx: &str, mut body: Value) -> Result<Occurrence> {
        body["transactionId"] = Value::String(tx.into());
        let req = self.request(Method::POST, None)?.json(&body);
        let response = self.run(req)?;
        graph::decode(&graph::read_response(response, StatusCode::CREATED)?)
    }

    pub fn update(&mut self, uid: &str, tag: &str, body: Value) -> Result<Occurrence> {
        let req = self
            .request(Method::PATCH, Some(uid))?
            .header(reqwest::header::IF_MATCH, tag)
            .json(&body);
        let response = self.run(req)?;
        ensure!(response.status() != StatusCode::NOT_FOUND, Review);
        let item: Occurrence = graph::decode(&graph::read_response(response, StatusCode::OK)?)?;
        ensure!(item.id == uid, Review);
        Ok(item)
    }

    pub fn delete(&mut self, uid: &str, tag: &str) -> Result<()> {
        let req = self
            .request(Method::DELETE, Some(uid))?
            .header(reqwest::header::IF_MATCH, tag);
        let response = self.run(req)?;
        ensure!(response.status() != StatusCode::NOT_FOUND, Review);
        graph::read_response(response, StatusCode::NO_CONTENT)?;
        Ok(())
    }
}
