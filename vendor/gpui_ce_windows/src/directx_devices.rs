// WhatNext patch over gpui_ce_windows 0.1.0: see the
// [patch.crates-io] note in the workspace root Cargo.toml.
// Device creation must survive a machine without matching
// DirectX SDK debug layers. Upstream requested
// D3D11_CREATE_DEVICE_DEBUG in debug builds whenever the
// DXGI debug interface answered, and a missing or
// mismatched SDK layer install then failed every adapter
// with DXGI_ERROR_SDK_COMPONENT_MISSING (0x887A002D),
// including the software adapter, so no window opened.
// Here the debug request is retried without the flag on
// that error, adapters are enumerated with EnumAdapters1
// so the Microsoft Basic Render software adapter is in
// the fallback list, the WARP adapter is tried explicitly
// after the enumerated adapters, and exhausting every
// adapter is a plain error instead of a panic.

use anyhow::{Context, Result};
use itertools::Itertools;
use windows::Win32::{
    Foundation::HMODULE,
    Graphics::{
        Direct3D::{
            D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
        },
        Direct3D11::{
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_DEBUG,
            D3D11_FEATURE_D3D10_X_HARDWARE_OPTIONS, D3D11_FEATURE_DATA_D3D10_X_HARDWARE_OPTIONS,
            D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
        },
        Dxgi::{
            CreateDXGIFactory2, DXGI_CREATE_FACTORY_DEBUG, DXGI_CREATE_FACTORY_FLAGS,
            DXGI_ERROR_NOT_FOUND, DXGI_ERROR_SDK_COMPONENT_MISSING, IDXGIAdapter1, IDXGIFactory6,
        },
    },
};

pub(crate) fn try_to_recover_from_device_lost<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    (0..5)
        .map(|i| {
            if i > 0 {
                // Add a small delay before retrying
                std::thread::sleep(std::time::Duration::from_millis(100 + i * 10));
            }
            f()
        })
        .find_or_last(Result::is_ok)
        .unwrap()
        .context("DirectXRenderer failed to recover from lost device after multiple attempts")
}

#[derive(Clone)]
pub(crate) struct DirectXDevices {
    pub(crate) adapter: IDXGIAdapter1,
    pub(crate) dxgi_factory: IDXGIFactory6,
    pub(crate) device: ID3D11Device,
    pub(crate) device_context: ID3D11DeviceContext,
}

impl DirectXDevices {
    pub(crate) fn new() -> Result<Self> {
        let debug_layer_available = check_debug_layer_available();
        let (dxgi_factory, debug_layer_available) =
            get_dxgi_factory(debug_layer_available).context("Creating DXGI factory")?;
        let (adapter, device, device_context, feature_level) =
            get_adapter(&dxgi_factory, debug_layer_available).context("Getting DXGI adapter")?;
        match feature_level {
            D3D_FEATURE_LEVEL_11_1 => {
                log::info!("Created device with Direct3D 11.1 feature level.")
            }
            D3D_FEATURE_LEVEL_11_0 => {
                log::info!("Created device with Direct3D 11.0 feature level.")
            }
            D3D_FEATURE_LEVEL_10_1 => {
                log::info!("Created device with Direct3D 10.1 feature level.")
            }
            other => {
                log::info!("Created device with Direct3D feature level {:#x}.", other.0)
            }
        }

        Ok(Self {
            adapter,
            dxgi_factory,
            device,
            device_context,
        })
    }
}

/// Whether an error chain carries the SDK component
/// missing HRESULT, the answer a debug-layer request gets
/// when the matching Graphics Tools layers are absent or
/// mismatched. That failure says nothing about the
/// adapter, so it is the one error worth a retry with the
/// debug flag dropped.
fn is_sdk_component_missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<windows::core::Error>()
        .is_some_and(|error| error.code() == DXGI_ERROR_SDK_COMPONENT_MISSING)
}

#[inline]
fn check_debug_layer_available() -> bool {
    #[cfg(debug_assertions)]
    {
        use windows::Win32::Graphics::Dxgi::{DXGIGetDebugInterface1, IDXGIInfoQueue};

        match unsafe { DXGIGetDebugInterface1::<IDXGIInfoQueue>(0) } {
            Ok(_) => true,
            Err(error) => {
                // Not a failure worth a warning: most machines
                // have no SDK debug layers, and device
                // creation below simply runs without them,
                // exactly as a release build does.
                log::info!(
                    "DirectX SDK debug layers are not available ({:#010x}); \
                     continuing without them.",
                    error.code().0 as u32
                );
                false
            }
        }
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// Creates the DXGI factory, returning whether the debug
/// layers may still be requested from device creation. A
/// debug factory that fails, SDK layers missing included,
/// retries as a plain factory and turns the debug request
/// off for the device too: the layers are one install, and
/// half of it answering is the mismatched case that used
/// to kill startup.
#[inline]
fn get_dxgi_factory(debug_layer_available: bool) -> Result<(IDXGIFactory6, bool)> {
    if debug_layer_available {
        match unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_DEBUG) } {
            Ok(factory) => return Ok((factory, true)),
            Err(error) => {
                log::warn!(
                    "Creating the DXGI debug factory failed ({error}); \
                     retrying without DirectX debugging features."
                );
            }
        }
    }
    let factory = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS::default())? };
    Ok((factory, false))
}

fn adapter_name(adapter: &IDXGIAdapter1) -> String {
    unsafe { adapter.GetDesc1() }
        .map(|desc| {
            String::from_utf16_lossy(&desc.Description)
                .trim_matches(char::from(0))
                .to_string()
        })
        .unwrap_or_else(|_| "unknown adapter".to_string())
}

/// Every adapter worth trying, hardware first: the
/// EnumAdapters1 enumeration, which unlike EnumAdapters
/// includes the render-only Microsoft Basic Render
/// software adapter, then the explicit WARP adapter when
/// enumeration did not already list it. A broken hardware
/// driver therefore falls back to software rendering
/// instead of no window.
fn candidate_adapters(dxgi_factory: &IDXGIFactory6) -> Vec<IDXGIAdapter1> {
    let mut adapters = Vec::new();
    for adapter_index in 0.. {
        match unsafe { dxgi_factory.EnumAdapters1(adapter_index) } {
            Ok(adapter) => adapters.push(adapter),
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(error) => {
                log::warn!("Enumerating DXGI adapters stopped early: {error}");
                break;
            }
        }
    }
    match unsafe { dxgi_factory.EnumWarpAdapter::<IDXGIAdapter1>() } {
        Ok(warp) => {
            let warp_luid = unsafe { warp.GetDesc1() }.map(|desc| desc.AdapterLuid);
            let already_listed = warp_luid.is_ok_and(|luid| {
                adapters.iter().any(|adapter| {
                    unsafe { adapter.GetDesc1() }
                        .is_ok_and(|desc| desc.AdapterLuid == luid)
                })
            });
            if !already_listed {
                adapters.push(warp);
            }
        }
        Err(error) => {
            log::warn!("The WARP software adapter is not available: {error}");
        }
    }
    adapters
}

#[inline]
fn get_adapter(
    dxgi_factory: &IDXGIFactory6,
    debug_layer_available: bool,
) -> Result<(
    IDXGIAdapter1,
    ID3D11Device,
    ID3D11DeviceContext,
    D3D_FEATURE_LEVEL,
)> {
    let mut debug_layer_available = debug_layer_available;
    let mut last_error: Option<anyhow::Error> = None;
    for adapter in candidate_adapters(dxgi_factory) {
        let name = adapter_name(&adapter);
        // Check to see whether the adapter supports Direct3D 11 and create
        // the device if it does.
        let attempt = |debug: bool| {
            let mut context: Option<ID3D11DeviceContext> = None;
            let mut feature_level = D3D_FEATURE_LEVEL::default();
            let device = get_device(
                &adapter,
                Some(&mut context),
                Some(&mut feature_level),
                debug,
            )?;
            let context = context.context("D3D11CreateDevice returned no device context")?;
            Ok::<_, anyhow::Error>((device, context, feature_level))
        };
        let result = match attempt(debug_layer_available) {
            Err(error) if debug_layer_available && is_sdk_component_missing(&error) => {
                // The DXGI debug interface answered but the
                // D3D11 SDK layers are missing or mismatched.
                // Drop the debug request for this and every
                // later adapter and try the same adapter
                // again, the release-build device path.
                log::warn!(
                    "DirectX SDK debug layers are missing or mismatched \
                     (0x887A002D); retrying {name} without them."
                );
                debug_layer_available = false;
                attempt(false)
            }
            result => result,
        };
        match result {
            Ok((device, context, feature_level)) => {
                log::info!("Using GPU: {name}");
                return Ok((adapter, device, context, feature_level));
            }
            Err(error) => {
                log::warn!("Creating a Direct3D 11 device on {name} failed: {error:#}");
                last_error = Some(error);
            }
        }
    }

    match last_error {
        Some(error) => Err(error.context(
            "no Direct3D 11 adapter could create a device, \
             hardware or software (WARP) alike",
        )),
        None => anyhow::bail!("no Direct3D 11 adapter was enumerated"),
    }
}

#[inline]
fn get_device(
    adapter: &IDXGIAdapter1,
    context: Option<*mut Option<ID3D11DeviceContext>>,
    feature_level: Option<*mut D3D_FEATURE_LEVEL>,
    debug_layer_available: bool,
) -> Result<ID3D11Device> {
    let mut device: Option<ID3D11Device> = None;
    let device_flags = if debug_layer_available {
        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_DEBUG
    } else {
        D3D11_CREATE_DEVICE_BGRA_SUPPORT
    };
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            device_flags,
            // 4x MSAA is required for Direct3D Feature Level 10.1 or better
            Some(&[
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
            ]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            feature_level,
            context,
        )?;
    }
    let device = device.context("D3D11CreateDevice returned no device")?;
    let mut data = D3D11_FEATURE_DATA_D3D10_X_HARDWARE_OPTIONS::default();
    unsafe {
        device
            .CheckFeatureSupport(
                D3D11_FEATURE_D3D10_X_HARDWARE_OPTIONS,
                &mut data as *mut _ as _,
                std::mem::size_of::<D3D11_FEATURE_DATA_D3D10_X_HARDWARE_OPTIONS>() as u32,
            )
            .context("Checking GPU device feature support")?;
    }
    if data
        .ComputeShaders_Plus_RawAndStructuredBuffers_Via_Shader_4_x
        .as_bool()
    {
        Ok(device)
    } else {
        Err(anyhow::anyhow!(
            "Required feature StructuredBuffer is not supported by GPU/driver"
        ))
    }
}
