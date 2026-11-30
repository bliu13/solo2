//! Trussed extension dispatch.
//!
//! Wires the StagingBackend (Hkdf, FsInfo, Manage, Chunked, Hpke,
//! WrapKeyToFile) and AuthBackend extensions used by fido-authenticator,
//! admin-app, secrets-app, piv-authenticator, and opcard.

use trussed::serde_extensions::{ExtensionDispatch, ExtensionId, ExtensionImpl};
#[cfg(feature = "auth")]
use trussed_auth::AuthExtension;
#[cfg(feature = "auth")]
use trussed_auth_backend::{AuthBackend, AuthContext, FilesystemLayout};
#[cfg(feature = "chunked")]
use trussed_chunked::ChunkedExtension;
#[cfg(feature = "fs-info")]
use trussed_fs_info::FsInfoExtension;
#[cfg(feature = "hkdf")]
use trussed_hkdf::HkdfExtension;
#[cfg(feature = "hpke")]
use trussed_hpke::HpkeExtension;
#[cfg(feature = "manage")]
use trussed_manage::ManageExtension;
use trussed_staging::{StagingBackend, StagingContext};
#[cfg(feature = "wrap-key-to-file")]
use trussed_wrap_key_to_file::WrapKeyToFileExtension;

pub struct Dispatch {
    staging_backend: StagingBackend,
    #[cfg(feature = "auth")]
    auth_backend: AuthBackend,
}

impl Default for Dispatch {
    fn default() -> Self {
        Self {
            staging_backend: StagingBackend::new(),
            #[cfg(feature = "auth")]
            auth_backend: AuthBackend::new(
                trussed_core::types::Location::Internal,
                FilesystemLayout::V0,
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendIds {
    StagingBackend,
    #[cfg(feature = "auth")]
    Auth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionIds {
    Auth = 0,
    Hkdf = 1,
    Manage = 2,
    WrapKeyToFile = 3,
    FsInfo = 4,
    Hpke = 5,
    Chunked = 6,
}

impl From<ExtensionIds> for u8 {
    fn from(id: ExtensionIds) -> u8 {
        id as u8
    }
}

impl TryFrom<u8> for ExtensionIds {
    type Error = trussed_core::Error;
    fn try_from(id: u8) -> Result<Self, trussed_core::Error> {
        match id {
            0 => Ok(Self::Auth),
            1 => Ok(Self::Hkdf),
            2 => Ok(Self::Manage),
            3 => Ok(Self::WrapKeyToFile),
            4 => Ok(Self::FsInfo),
            5 => Ok(Self::Hpke),
            6 => Ok(Self::Chunked),
            _ => Err(trussed_core::Error::FunctionNotSupported),
        }
    }
}

#[cfg(feature = "auth")]
impl ExtensionId<AuthExtension> for Dispatch {
    type Id = ExtensionIds;
    const ID: ExtensionIds = ExtensionIds::Auth;
}
#[cfg(feature = "chunked")]
impl ExtensionId<ChunkedExtension> for Dispatch {
    type Id = ExtensionIds;
    const ID: ExtensionIds = ExtensionIds::Chunked;
}
#[cfg(feature = "fs-info")]
impl ExtensionId<FsInfoExtension> for Dispatch {
    type Id = ExtensionIds;
    const ID: ExtensionIds = ExtensionIds::FsInfo;
}
#[cfg(feature = "hkdf")]
impl ExtensionId<HkdfExtension> for Dispatch {
    type Id = ExtensionIds;
    const ID: ExtensionIds = ExtensionIds::Hkdf;
}
#[cfg(feature = "hpke")]
impl ExtensionId<HpkeExtension> for Dispatch {
    type Id = ExtensionIds;
    const ID: ExtensionIds = ExtensionIds::Hpke;
}
#[cfg(feature = "manage")]
impl ExtensionId<ManageExtension> for Dispatch {
    type Id = ExtensionIds;
    const ID: ExtensionIds = ExtensionIds::Manage;
}
#[cfg(feature = "wrap-key-to-file")]
impl ExtensionId<WrapKeyToFileExtension> for Dispatch {
    type Id = ExtensionIds;
    const ID: ExtensionIds = ExtensionIds::WrapKeyToFile;
}

#[derive(Default)]
pub struct RunnerContext {
    #[cfg(feature = "auth")]
    pub auth: AuthContext,
    pub staging: StagingContext,
}

impl ExtensionDispatch for Dispatch {
    type BackendId = BackendIds;
    type Context = RunnerContext;
    type ExtensionId = ExtensionIds;

    fn core_request<P: trussed::platform::Platform>(
        &mut self,
        backend: &Self::BackendId,
        ctx: &mut trussed::types::Context<Self::Context>,
        request: &trussed_core::api::Request,
        resources: &mut trussed::service::ServiceResources<P>,
    ) -> Result<trussed_core::api::Reply, trussed_core::Error> {
        use trussed::backend::Backend;
        match backend {
            BackendIds::StagingBackend => self.staging_backend.request(
                &mut ctx.core,
                &mut ctx.backends.staging,
                request,
                resources,
            ),
            #[cfg(feature = "auth")]
            BackendIds::Auth => {
                self.auth_backend
                    .request(&mut ctx.core, &mut ctx.backends.auth, request, resources)
            }
        }
    }

    fn extension_request<P: trussed::platform::Platform>(
        &mut self,
        _backend: &Self::BackendId,
        extension: &Self::ExtensionId,
        ctx: &mut trussed::types::Context<Self::Context>,
        request: &trussed_core::api::request::SerdeExtension,
        resources: &mut trussed::service::ServiceResources<P>,
    ) -> Result<trussed_core::api::reply::SerdeExtension, trussed_core::Error> {
        // Same-address-space staging extension call; factored to keep the ID ->
        // implementation table explicit.
        #[allow(unused_macros)]
        macro_rules! staging {
            ($ext:ty) => {
                ExtensionImpl::<$ext>::extension_request_serialized(
                    &mut self.staging_backend,
                    &mut ctx.core,
                    &mut ctx.backends.staging,
                    request,
                    resources,
                )
            };
        }

        match extension {
            #[cfg(feature = "auth")]
            ExtensionIds::Auth => self.auth_backend.extension_request_serialized(
                &mut ctx.core,
                &mut ctx.backends.auth,
                request,
                resources,
            ),

            #[cfg(feature = "fs-info")]
            ExtensionIds::FsInfo => staging!(FsInfoExtension),
            #[cfg(feature = "hkdf")]
            ExtensionIds::Hkdf => staging!(HkdfExtension),
            #[cfg(feature = "hpke")]
            ExtensionIds::Hpke => staging!(HpkeExtension),
            #[cfg(feature = "manage")]
            ExtensionIds::Manage => staging!(ManageExtension),
            #[cfg(feature = "wrap-key-to-file")]
            ExtensionIds::WrapKeyToFile => staging!(WrapKeyToFileExtension),
            #[cfg(feature = "chunked")]
            ExtensionIds::Chunked => staging!(ChunkedExtension),

            // IDs remain valid; a backend compiled out of this firmware rejects.
            #[allow(unreachable_patterns)]
            _ => Err(trussed_core::Error::FunctionNotSupported),
        }
    }
}
