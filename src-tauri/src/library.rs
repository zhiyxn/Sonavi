use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::connection::{ConnectedSession, ConnectionService};
use crate::diagnostics::NetworkDiagnosticRecorder;
use crate::media_handles::{MediaHandle, MediaHandleRegistry};
use crate::models::{
    AlbumDetail, AlbumPage, AlbumPageRequest, AlbumSummary, ApiResult, ArtistDetail, ArtistIndex,
    ArtistLibrary, ArtistSummary, CreatePlaylistRequest, DeletePlaylistRequest, LyricsPayload,
    LyricsRequest, MutationSuccess, PausedQueueTrack, PlaybackReportRequest, PlaybackReportSuccess,
    PlaybackStreamMode, PlaylistDetail, PlaylistSummary, SearchRequest, SearchResultPage,
    SetStarredRequest, StarredLibrary, TrackPlaybackInfo, TrackSummary, UpdatePlaylistRequest,
};
use crate::network::NetworkPolicyService;
use crate::opensubsonic::{
    ConnectionFailure, OpenSubsonicClient, RawAlbum, RawArtist, RawTrack, Search3Params,
};

pub struct LibraryService {
    connection: Arc<ConnectionService>,
    network_policy: Arc<NetworkPolicyService>,
    diagnostics: Arc<NetworkDiagnosticRecorder>,
    handles: Arc<MediaHandleRegistry>,
    searches: Mutex<HashMap<String, (String, CancellationToken)>>,
}

impl LibraryService {
    pub fn new(
        connection: Arc<ConnectionService>,
        network_policy: Arc<NetworkPolicyService>,
        diagnostics: Arc<NetworkDiagnosticRecorder>,
        handles: Arc<MediaHandleRegistry>,
    ) -> Self {
        Self {
            connection,
            network_policy,
            diagnostics,
            handles,
            searches: Mutex::new(HashMap::new()),
        }
    }

    pub async fn list_albums(&self, request: AlbumPageRequest) -> ApiResult<AlbumPage> {
        if (request.list_type != "newest" && request.list_type != "alphabeticalByName")
            || request.size == 0
            || request.size > 100
        {
            return ApiResult::err("invalid-input", "音乐库会话参数无效。", false);
        }
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::get_album_list2(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            &request.list_type,
            request.offset,
            request.size,
            request.attempt,
        )
        .await
        {
            Ok(albums) => {
                let count = albums.len() as u32;
                let items = albums
                    .into_iter()
                    .map(|a| self.map_album(&request.session_id, a))
                    .collect();
                ApiResult::ok(AlbumPage {
                    items,
                    next_offset: request.offset + count,
                    has_more: count == request.size,
                })
            }
            Err(err) => failure(err),
        }
    }

    pub async fn get_album(&self, session_id: &str, album_id: &str) -> ApiResult<AlbumDetail> {
        if album_id.is_empty() || album_id.len() > 1024 {
            return ApiResult::err("invalid-input", "专辑请求参数无效。", false);
        }
        let Some(session) = self.connection.get_session(session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::get_album(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            album_id,
        )
        .await
        {
            Ok(detail) => {
                let fallback_cover = detail.album.cover_art_id.clone();
                let summary = self.map_album(session_id, detail.album);
                let tracks = detail
                    .tracks
                    .into_iter()
                    .map(|t| self.map_track(&session, t, fallback_cover.as_deref()))
                    .collect();
                ApiResult::ok(AlbumDetail {
                    id: summary.id,
                    name: summary.name,
                    artist: summary.artist,
                    year: summary.year,
                    song_count: summary.song_count,
                    duration: summary.duration,
                    cover_url: summary.cover_url,
                    starred: summary.starred,
                    tracks,
                })
            }
            Err(err) => failure(err),
        }
    }

    pub async fn list_artists(&self, session_id: &str) -> ApiResult<ArtistLibrary> {
        let Some(session) = self.connection.get_session(session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::get_artists(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
        )
        .await
        {
            Ok(indexes) => ApiResult::ok(ArtistLibrary {
                indexes: indexes
                    .into_iter()
                    .map(|idx| ArtistIndex {
                        name: idx.name,
                        artists: idx
                            .artists
                            .into_iter()
                            .map(|a| self.map_artist(session_id, a))
                            .collect(),
                    })
                    .collect(),
            }),
            Err(err) => failure(err),
        }
    }

    pub async fn get_artist(&self, session_id: &str, artist_id: &str) -> ApiResult<ArtistDetail> {
        if artist_id.is_empty() || artist_id.len() > 1024 {
            return ApiResult::err("invalid-input", "艺术家请求参数无效。", false);
        }
        let Some(session) = self.connection.get_session(session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::get_artist(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            artist_id,
        )
        .await
        {
            Ok(detail) => {
                let summary = self.map_artist(session_id, detail.artist);
                let albums = detail
                    .albums
                    .into_iter()
                    .map(|a| self.map_album(session_id, a))
                    .collect();
                ApiResult::ok(ArtistDetail {
                    id: summary.id,
                    name: summary.name,
                    album_count: summary.album_count,
                    cover_url: summary.cover_url,
                    starred: summary.starred,
                    albums,
                })
            }
            Err(err) => failure(err),
        }
    }

    pub async fn search(&self, request: SearchRequest) -> ApiResult<SearchResultPage> {
        if request.query.len() > 200
            || request.artist_count > 500
            || request.album_count > 500
            || request.track_count > 500
            || (request.artist_count + request.album_count + request.track_count) == 0
        {
            return ApiResult::err("invalid-input", "搜索参数无效。", false);
        }
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };

        let token = CancellationToken::new();
        {
            let mut map = self.searches.lock();
            if let Some((_, old)) = map.insert(
                request.request_id.clone(),
                (request.session_id.clone(), token.clone()),
            ) {
                old.cancel();
            }
        }

        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let result = OpenSubsonicClient::search3(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            &Search3Params {
                query: request.query.trim().to_string(),
                artist_offset: request.artist_offset,
                album_offset: request.album_offset,
                track_offset: request.track_offset,
                artist_count: request.artist_count,
                album_count: request.album_count,
                track_count: request.track_count,
            },
            token.clone(),
        )
        .await;

        {
            let mut map = self.searches.lock();
            map.remove(&request.request_id);
        }

        match result {
            Ok(raw) => {
                let artists: Vec<ArtistSummary> = raw
                    .artists
                    .into_iter()
                    .map(|a| self.map_artist(&request.session_id, a))
                    .collect();
                let albums: Vec<AlbumSummary> = raw
                    .albums
                    .into_iter()
                    .map(|a| self.map_album(&request.session_id, a))
                    .collect();
                let tracks: Vec<TrackSummary> = raw
                    .tracks
                    .into_iter()
                    .map(|t| self.map_track(&session, t, None))
                    .collect();
                let artist_returned = artists.len() as u32;
                let album_returned = albums.len() as u32;
                let track_returned = tracks.len() as u32;
                let artist_has_more =
                    request.artist_count > 0 && artist_returned == request.artist_count;
                let album_has_more =
                    request.album_count > 0 && album_returned == request.album_count;
                let track_has_more =
                    request.track_count > 0 && track_returned == request.track_count;
                ApiResult::ok(SearchResultPage {
                    artists,
                    albums,
                    tracks,
                    artist_next_offset: request.artist_offset.saturating_add(artist_returned),
                    album_next_offset: request.album_offset.saturating_add(album_returned),
                    track_next_offset: request.track_offset.saturating_add(track_returned),
                    artist_has_more,
                    album_has_more,
                    track_has_more,
                })
            }
            Err(err) => failure(err),
        }
    }

    pub fn cancel_search(&self, session_id: &str, request_id: &str) -> bool {
        if self.connection.get_session(session_id).is_none() {
            return false;
        }
        let mut map = self.searches.lock();
        if let Some((owner_session, _)) = map.get(request_id) {
            if owner_session == session_id {
                if let Some((_, token)) = map.remove(request_id) {
                    token.cancel();
                    return true;
                }
            }
        }
        false
    }

    pub fn cancel_session_searches(&self, session_id: &str) {
        let mut map = self.searches.lock();
        map.retain(|_, (owner, token)| {
            if owner == session_id {
                token.cancel();
                false
            } else {
                true
            }
        });
    }

    pub async fn list_starred(&self, session_id: &str) -> ApiResult<StarredLibrary> {
        let Some(session) = self.connection.get_session(session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::get_starred2(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
        )
        .await
        {
            Ok(raw) => ApiResult::ok(StarredLibrary {
                artists: raw
                    .artists
                    .into_iter()
                    .map(|a| self.map_artist(session_id, a))
                    .collect(),
                albums: raw
                    .albums
                    .into_iter()
                    .map(|a| self.map_album(session_id, a))
                    .collect(),
                tracks: raw
                    .tracks
                    .into_iter()
                    .map(|t| self.map_track(&session, t, None))
                    .collect(),
            }),
            Err(err) => failure(err),
        }
    }

    pub async fn set_starred(&self, request: SetStarredRequest) -> ApiResult<MutationSuccess> {
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::set_starred(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            &request.target_type,
            &request.target_id,
            request.starred,
        )
        .await
        {
            Ok(()) => ApiResult::ok(MutationSuccess { changed: true }),
            Err(err) => failure(err),
        }
    }

    pub async fn list_playlists(&self, session_id: &str) -> ApiResult<Vec<PlaylistSummary>> {
        let Some(session) = self.connection.get_session(session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::get_playlists(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
        )
        .await
        {
            Ok(list) => ApiResult::ok(list),
            Err(err) => failure(err),
        }
    }

    pub async fn get_playlist(
        &self,
        session_id: &str,
        playlist_id: &str,
    ) -> ApiResult<PlaylistDetail> {
        let Some(session) = self.connection.get_session(session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::get_playlist(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            playlist_id,
        )
        .await
        {
            Ok(detail) => ApiResult::ok(PlaylistDetail {
                id: detail.summary.id,
                name: detail.summary.name,
                owner: detail.summary.owner,
                public: detail.summary.public,
                song_count: detail.summary.song_count,
                duration: detail.summary.duration,
                comment: detail.summary.comment,
                created: detail.summary.created,
                changed: detail.summary.changed,
                tracks: detail
                    .tracks
                    .into_iter()
                    .map(|t| self.map_track(&session, t, None))
                    .collect(),
            }),
            Err(err) => failure(err),
        }
    }

    pub async fn create_playlist(
        &self,
        request: CreatePlaylistRequest,
    ) -> ApiResult<MutationSuccess> {
        if request.name.trim().is_empty() || request.name.len() > 200 || request.song_ids.len() > 1000 {
            return ApiResult::err("invalid-input", "新建歌单参数无效。", false);
        }
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::create_playlist(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            request.name.trim(),
            &request.song_ids,
        )
        .await
        {
            Ok(()) => ApiResult::ok(MutationSuccess { changed: true }),
            Err(err) => failure(err),
        }
    }

    pub async fn update_playlist(
        &self,
        request: UpdatePlaylistRequest,
    ) -> ApiResult<MutationSuccess> {
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::update_playlist(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            &request.playlist_id,
            request.name.as_deref(),
            request.comment.as_deref(),
            request.public,
            request.song_ids_to_add.as_deref(),
            request.song_indexes_to_remove.as_deref(),
        )
        .await
        {
            Ok(()) => ApiResult::ok(MutationSuccess { changed: true }),
            Err(err) => failure(err),
        }
    }

    pub async fn delete_playlist(
        &self,
        request: DeletePlaylistRequest,
    ) -> ApiResult<MutationSuccess> {
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::delete_playlist(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            &request.playlist_id,
        )
        .await
        {
            Ok(()) => ApiResult::ok(MutationSuccess { changed: true }),
            Err(err) => failure(err),
        }
    }

    pub async fn get_lyrics(&self, request: LyricsRequest) -> ApiResult<LyricsPayload> {
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let res = if session.supports_extension("songLyrics") {
            OpenSubsonicClient::get_lyrics_by_song_id(
                &client,
                &self.diagnostics,
                proxy_mode,
                &session.credential.server_url,
                &session.credential.username,
                &session.credential.password,
                &request.track_id,
            )
            .await
        } else {
            OpenSubsonicClient::get_legacy_lyrics(
                &client,
                &self.diagnostics,
                proxy_mode,
                &session.credential.server_url,
                &session.credential.username,
                &session.credential.password,
                &request.artist,
                &request.title,
            )
            .await
        };
        match res {
            Ok(payload) => ApiResult::ok(payload),
            Err(err) => failure(err),
        }
    }

    pub async fn report_playback(
        &self,
        request: PlaybackReportRequest,
    ) -> ApiResult<PlaybackReportSuccess> {
        let Some(session) = self.connection.get_session(&request.session_id) else {
            return not_connected();
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        match OpenSubsonicClient::scrobble(
            &client,
            &self.diagnostics,
            proxy_mode,
            &session.credential.server_url,
            &session.credential.username,
            &session.credential.password,
            &request.track_id,
            request.submission,
            request.played_at_ms,
        )
        .await
        {
            Ok(()) => ApiResult::ok(PlaybackReportSuccess { reported: true }),
            Err(err) => failure(err),
        }
    }

    pub fn rehydrate_tracks(
        &self,
        session_id: &str,
        tracks: &[PausedQueueTrack],
    ) -> Vec<TrackSummary> {
        let Some(session) = self.connection.get_session(session_id) else {
            return Vec::new();
        };
        tracks
            .iter()
            .map(|t| {
                self.map_track(
                    &session,
                    RawTrack {
                        id: t.id.clone(),
                        title: t.title.clone(),
                        artist: t.artist.clone(),
                        album: t.album.clone(),
                        duration: t.duration,
                        track: t.track,
                        disc: t.disc,
                        content_type: t.content_type.clone(),
                        cover_art_id: t.cover_art_id.clone(),
                        starred: t.starred,
                    },
                    None,
                )
            })
            .collect()
    }

    fn create_cover_url(&self, session_id: &str, cover_art_id: &str) -> String {
        self.handles.create(MediaHandle::Cover {
            session_id: session_id.to_string(),
            resource_id: cover_art_id.to_string(),
        })
    }

    fn map_album(&self, session_id: &str, raw: RawAlbum) -> AlbumSummary {
        AlbumSummary {
            id: raw.id,
            name: raw.name,
            artist: raw.artist,
            year: raw.year,
            song_count: raw.song_count,
            duration: raw.duration,
            cover_url: raw
                .cover_art_id
                .as_deref()
                .map(|cid| self.create_cover_url(session_id, cid)),
            starred: raw.starred,
        }
    }

    fn map_artist(&self, session_id: &str, raw: RawArtist) -> ArtistSummary {
        ArtistSummary {
            id: raw.id,
            name: raw.name,
            album_count: raw.album_count,
            cover_url: raw
                .cover_art_id
                .as_deref()
                .map(|cid| self.create_cover_url(session_id, cid)),
            starred: raw.starred,
        }
    }

    fn map_track(
        &self,
        session: &ConnectedSession,
        raw: RawTrack,
        fallback_cover_id: Option<&str>,
    ) -> TrackSummary {
        let resolved_cover = raw.cover_art_id.as_deref().or(fallback_cover_id);
        let supports_transcode_offset = session.supports_extension("transcodeOffset");
        let plan = self
            .network_policy
            .create_playback_plan(raw.content_type.as_deref(), supports_transcode_offset);

        let create_audio = |mode: PlaybackStreamMode| {
            let (mode_str, bitrate) = match mode {
                PlaybackStreamMode::Original => ("original".to_string(), None),
                PlaybackStreamMode::Transcode => ("transcode".to_string(), plan.max_bit_rate),
            };
            self.handles.create(MediaHandle::Audio {
                session_id: session.session_id.clone(),
                resource_id: raw.id.clone(),
                stream_mode: Some(mode_str),
                max_bit_rate: bitrate,
                time_offset: None,
            })
        };

        TrackSummary {
            id: raw.id.clone(),
            title: raw.title,
            artist: raw.artist,
            album: raw.album,
            duration: raw.duration,
            track: raw.track,
            disc: raw.disc,
            content_type: raw.content_type,
            cover_url: resolved_cover.map(|cid| self.create_cover_url(&session.session_id, cid)),
            stream_url: create_audio(plan.stream_mode),
            fallback_stream_url: plan
                .fallback_to_transcode
                .then(|| create_audio(PlaybackStreamMode::Transcode)),
            playback: TrackPlaybackInfo {
                stream_mode: plan.stream_mode,
                seek_mode: plan.seek_mode,
                reason: plan.reason,
            },
            starred: raw.starred,
        }
    }
}

fn not_connected<T>() -> ApiResult<T> {
    ApiResult::err("not-connected", "连接会话已失效，请重新连接服务器。", false)
}

fn failure<T>(err: ConnectionFailure) -> ApiResult<T> {
    let code = if err.code == "network" || err.retryable {
        "network"
    } else {
        "server-response"
    };
    ApiResult::err(code, err.message, err.retryable)
}
