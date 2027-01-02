# r188 constants.js 211 个直接值对照

[固定源码](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/constants.js)，MIT。Rust 源码基线 `e225002cf736760f45bcbb678b94783cc28f990d`，同一提交新增实际 typed string/numeric 数据入口。211 个直接 export 已逐值分类：157 部分、48 后续门控、6 明确缺失；不是运行兼容率。

“部分”仅指实际 native typed data、已有 metadata 或等价子集，**不表示** renderer、shader、GPU、压缩格式解码、设备或全域行为已实现。数值来源为原版显式常量，而非 Rust enum 顺序。输入、动画、backend 专用常量仅列源值和门控，不新增相关功能。多成员对象作为一个源 export 行保留全部键值。

| r188 export | exact value | Rust 对应 / 边界 | 状态 |
|---|---|---|---|
| `REVISION` | `'188'` | reference metadata pinned r188; not a native runtime revision property | 部分 |
| `MOUSE` | `{ LEFT: 0, MIDDLE: 1, RIGHT: 2, ROTATE: 0, DOLLY: 1, PAN: 2 }` | host controls / platform input, no current native behavior | 后续门控 |
| `TOUCH` | `{ ROTATE: 0, PAN: 1, DOLLY_PAN: 2, DOLLY_ROTATE: 3 }` | host controls / platform input, no current native behavior | 后续门控 |
| `CullFaceNone` | `0` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `CullFaceBack` | `1` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `CullFaceFront` | `2` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `CullFaceFrontBack` | `3` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `BasicShadowMap` | `0` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `PCFShadowMap` | `1` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `PCFSoftShadowMap` | `2` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `VSMShadowMap` | `3` | renderer policy; not MaterialSide or Light ShadowMapType (scalar format) | 后续门控 |
| `FrontSide` | `0` | MaterialSide::Front (typed ID) | 部分 |
| `BackSide` | `1` | MaterialSide::Back (typed ID) | 部分 |
| `DoubleSide` | `2` | MaterialSide::Double (typed ID) | 部分 |
| `NoBlending` | `0` | Blending::None (typed ID) | 部分 |
| `NormalBlending` | `1` | Blending::Normal (typed ID) | 部分 |
| `AdditiveBlending` | `2` | Blending::Additive (typed ID) | 部分 |
| `SubtractiveBlending` | `3` | Blending::Subtractive (typed ID) | 部分 |
| `MultiplyBlending` | `4` | Blending::Multiply (typed ID) | 部分 |
| `CustomBlending` | `5` | Blending::Custom (typed ID) | 部分 |
| `MaterialBlending` | `6` | renderer material/custom execution; typed mapping deliberately rejects | 后续门控 |
| `AddEquation` | `100` | BlendEquation::Add (typed ID) | 部分 |
| `SubtractEquation` | `101` | BlendEquation::Subtract (typed ID) | 部分 |
| `ReverseSubtractEquation` | `102` | BlendEquation::ReverseSubtract (typed ID) | 部分 |
| `MinEquation` | `103` | BlendEquation::Min (typed ID) | 部分 |
| `MaxEquation` | `104` | BlendEquation::Max (typed ID) | 部分 |
| `ZeroFactor` | `200` | BlendFactor::Zero (typed ID) | 部分 |
| `OneFactor` | `201` | BlendFactor::One (typed ID) | 部分 |
| `SrcColorFactor` | `202` | BlendFactor::SrcColor (typed ID) | 部分 |
| `OneMinusSrcColorFactor` | `203` | BlendFactor::OneMinusSrcColor (typed ID) | 部分 |
| `SrcAlphaFactor` | `204` | BlendFactor::SrcAlpha (typed ID) | 部分 |
| `OneMinusSrcAlphaFactor` | `205` | BlendFactor::OneMinusSrcAlpha (typed ID) | 部分 |
| `DstAlphaFactor` | `206` | BlendFactor::DstAlpha (typed ID) | 部分 |
| `OneMinusDstAlphaFactor` | `207` | BlendFactor::OneMinusDstAlpha (typed ID) | 部分 |
| `DstColorFactor` | `208` | BlendFactor::DstColor (typed ID) | 部分 |
| `OneMinusDstColorFactor` | `209` | BlendFactor::OneMinusDstColor (typed ID) | 部分 |
| `SrcAlphaSaturateFactor` | `210` | BlendFactor::SrcAlphaSaturate (typed ID) | 部分 |
| `ConstantColorFactor` | `211` | BlendFactor::ConstantColor (typed ID) | 部分 |
| `OneMinusConstantColorFactor` | `212` | BlendFactor::OneMinusConstantColor (typed ID) | 部分 |
| `ConstantAlphaFactor` | `213` | BlendFactor::ConstantAlpha (typed ID) | 部分 |
| `OneMinusConstantAlphaFactor` | `214` | BlendFactor::OneMinusConstantAlpha (typed ID) | 部分 |
| `NeverDepth` | `0` | DepthFunction::Never (typed ID) | 部分 |
| `AlwaysDepth` | `1` | DepthFunction::Always (typed ID) | 部分 |
| `LessDepth` | `2` | DepthFunction::Less (typed ID) | 部分 |
| `LessEqualDepth` | `3` | DepthFunction::LessEqual (typed ID) | 部分 |
| `EqualDepth` | `4` | DepthFunction::Equal (typed ID) | 部分 |
| `GreaterEqualDepth` | `5` | DepthFunction::GreaterEqual (typed ID) | 部分 |
| `GreaterDepth` | `6` | DepthFunction::Greater (typed ID) | 部分 |
| `NotEqualDepth` | `7` | DepthFunction::NotEqual (typed ID) | 部分 |
| `MultiplyOperation` | `0` | legacy material environment combine enum absent, actual material/env behavior not inferred | 缺失 |
| `MixOperation` | `1` | legacy material environment combine enum absent, actual material/env behavior not inferred | 缺失 |
| `AddOperation` | `2` | legacy material environment combine enum absent, actual material/env behavior not inferred | 缺失 |
| `NoToneMapping` | `0` | ToneMapping::NoToneMapping (typed ID) | 部分 |
| `LinearToneMapping` | `1` | ToneMapping::Linear (typed ID) | 部分 |
| `ReinhardToneMapping` | `2` | ToneMapping::Reinhard (typed ID) | 部分 |
| `CineonToneMapping` | `3` | ToneMapping::Cineon (typed ID) | 部分 |
| `ACESFilmicToneMapping` | `4` | ToneMapping::AcesFilmic (typed ID) | 部分 |
| `CustomToneMapping` | `5` | renderer material/custom execution; typed mapping deliberately rejects | 后续门控 |
| `AgXToneMapping` | `6` | ToneMapping::AgX (typed ID) | 部分 |
| `NeutralToneMapping` | `7` | ToneMapping::Neutral (typed ID) | 部分 |
| `AttachedBindMode` | `'attached'` | animation / skin stage #184 | 后续门控 |
| `DetachedBindMode` | `'detached'` | animation / skin stage #184 | 后续门控 |
| `UVMapping` | `300` | TextureMapping::Uv (typed ID) | 部分 |
| `CubeReflectionMapping` | `301` | TextureMapping::CubeReflection (typed ID) | 部分 |
| `CubeRefractionMapping` | `302` | TextureMapping::CubeRefraction (typed ID) | 部分 |
| `EquirectangularReflectionMapping` | `303` | TextureMapping::EquirectangularReflection (typed ID) | 部分 |
| `EquirectangularRefractionMapping` | `304` | TextureMapping::EquirectangularRefraction (typed ID) | 部分 |
| `RepeatWrapping` | `1000` | Wrapping::Repeat (typed ID) | 部分 |
| `ClampToEdgeWrapping` | `1001` | Wrapping::ClampToEdge (typed ID) | 部分 |
| `MirroredRepeatWrapping` | `1002` | Wrapping::MirroredRepeat (typed ID) | 部分 |
| `NearestFilter` | `1003` | TextureFilter::Nearest (typed ID) | 部分 |
| `NearestMipmapNearestFilter` | `1004` | TextureFilter::NearestMipmapNearest (typed ID) | 部分 |
| `NearestMipMapNearestFilter` | `1004` | TextureFilter::NearestMipmapNearest (typed ID) | 部分 |
| `NearestMipmapLinearFilter` | `1005` | TextureFilter::NearestMipmapLinear (typed ID) | 部分 |
| `NearestMipMapLinearFilter` | `1005` | TextureFilter::NearestMipmapLinear (typed ID) | 部分 |
| `LinearFilter` | `1006` | TextureFilter::Linear (typed ID) | 部分 |
| `LinearMipmapNearestFilter` | `1007` | TextureFilter::LinearMipmapNearest (typed ID) | 部分 |
| `LinearMipMapNearestFilter` | `1007` | TextureFilter::LinearMipmapNearest (typed ID) | 部分 |
| `LinearMipmapLinearFilter` | `1008` | TextureFilter::LinearMipmapLinear (typed ID) | 部分 |
| `LinearMipMapLinearFilter` | `1008` | TextureFilter::LinearMipmapLinear (typed ID) | 部分 |
| `UnsignedByteType` | `1009` | ThreeTextureType::UnsignedByte (typed ID), ShadowMapType::UnsignedByte | 部分 |
| `ByteType` | `1010` | ThreeTextureType::Byte (typed ID) | 部分 |
| `ShortType` | `1011` | ThreeTextureType::Short (typed ID) | 部分 |
| `UnsignedShortType` | `1012` | ThreeTextureType::UnsignedShort (typed ID), ShadowMapType::UnsignedShort | 部分 |
| `IntType` | `1013` | ThreeTextureType::Int (typed ID) | 部分 |
| `UnsignedIntType` | `1014` | ThreeTextureType::UnsignedInt (typed ID), ShadowMapType::UnsignedInt | 部分 |
| `FloatType` | `1015` | ThreeTextureType::Float (typed ID), ShadowMapType::Float | 部分 |
| `HalfFloatType` | `1016` | ThreeTextureType::HalfFloat (typed ID), ShadowMapType::HalfFloat | 部分 |
| `UnsignedShort4444Type` | `1017` | ThreeTextureType::UnsignedShort4444 (typed ID) | 部分 |
| `UnsignedShort5551Type` | `1018` | ThreeTextureType::UnsignedShort5551 (typed ID) | 部分 |
| `UnsignedInt248Type` | `1020` | not accepted by native typed byte-layout enum, no backend feature asserted | 缺失 |
| `UnsignedInt5999Type` | `35902` | ThreeTextureType::UnsignedInt5999 (typed ID) | 部分 |
| `UnsignedInt101111Type` | `35899` | ThreeTextureType::UnsignedInt101111 (typed ID) | 部分 |
| `AlphaFormat` | `1021` | ThreeTextureFormat::Alpha (typed ID) | 部分 |
| `RGBFormat` | `1022` | ThreeTextureFormat::Rgb (typed ID), PixelFormat::Rgb | 部分 |
| `RGBAFormat` | `1023` | ThreeTextureFormat::Rgba (typed ID), PixelFormat::Rgba | 部分 |
| `DepthFormat` | `1026` | PixelFormat::Depth (typed ID) | 部分 |
| `DepthStencilFormat` | `1027` | not accepted by native typed byte-layout enum, no backend feature asserted | 缺失 |
| `RedFormat` | `1028` | ThreeTextureFormat::Red (typed ID), PixelFormat::Red | 部分 |
| `RedIntegerFormat` | `1029` | ThreeTextureFormat::RedInteger (typed ID) | 部分 |
| `RGFormat` | `1030` | ThreeTextureFormat::Rg (typed ID), PixelFormat::RedGreen | 部分 |
| `RGIntegerFormat` | `1031` | ThreeTextureFormat::RgInteger (typed ID) | 部分 |
| `RGBIntegerFormat` | `1032` | not accepted by native typed byte-layout enum, no backend feature asserted | 缺失 |
| `RGBAIntegerFormat` | `1033` | ThreeTextureFormat::RgbaInteger (typed ID) | 部分 |
| `RGB_S3TC_DXT1_Format` | `33776` | ThreeTextureFormat::RgbS3tcDxt1 (typed ID) | 部分 |
| `RGBA_S3TC_DXT1_Format` | `33777` | ThreeTextureFormat::RgbaS3tcDxt1 (typed ID) | 部分 |
| `RGBA_S3TC_DXT3_Format` | `33778` | ThreeTextureFormat::RgbaS3tcDxt3 (typed ID) | 部分 |
| `RGBA_S3TC_DXT5_Format` | `33779` | ThreeTextureFormat::RgbaS3tcDxt5 (typed ID) | 部分 |
| `RGB_PVRTC_4BPPV1_Format` | `35840` | ThreeTextureFormat::RgbPvrtc4bppV1 (typed ID) | 部分 |
| `RGB_PVRTC_2BPPV1_Format` | `35841` | ThreeTextureFormat::RgbPvrtc2bppV1 (typed ID) | 部分 |
| `RGBA_PVRTC_4BPPV1_Format` | `35842` | ThreeTextureFormat::RgbaPvrtc4bppV1 (typed ID) | 部分 |
| `RGBA_PVRTC_2BPPV1_Format` | `35843` | ThreeTextureFormat::RgbaPvrtc2bppV1 (typed ID) | 部分 |
| `RGB_ETC1_Format` | `36196` | ThreeTextureFormat::RgbEtc1 (typed ID) | 部分 |
| `RGB_ETC2_Format` | `37492` | ThreeTextureFormat::RgbEtc2 (typed ID) | 部分 |
| `RGBA_ETC2_EAC_Format` | `37496` | ThreeTextureFormat::RgbaEtc2Eac (typed ID) | 部分 |
| `R11_EAC_Format` | `37488` | ThreeTextureFormat::R11Eac (typed ID) | 部分 |
| `SIGNED_R11_EAC_Format` | `37489` | ThreeTextureFormat::SignedR11Eac (typed ID) | 部分 |
| `RG11_EAC_Format` | `37490` | ThreeTextureFormat::Rg11Eac (typed ID) | 部分 |
| `SIGNED_RG11_EAC_Format` | `37491` | ThreeTextureFormat::SignedRg11Eac (typed ID) | 部分 |
| `RGBA_ASTC_4x4_Format` | `37808` | ThreeTextureFormat::RgbaAstc4x4 (typed ID) | 部分 |
| `RGBA_ASTC_5x4_Format` | `37809` | ThreeTextureFormat::RgbaAstc5x4 (typed ID) | 部分 |
| `RGBA_ASTC_5x5_Format` | `37810` | ThreeTextureFormat::RgbaAstc5x5 (typed ID) | 部分 |
| `RGBA_ASTC_6x5_Format` | `37811` | ThreeTextureFormat::RgbaAstc6x5 (typed ID) | 部分 |
| `RGBA_ASTC_6x6_Format` | `37812` | ThreeTextureFormat::RgbaAstc6x6 (typed ID) | 部分 |
| `RGBA_ASTC_8x5_Format` | `37813` | ThreeTextureFormat::RgbaAstc8x5 (typed ID) | 部分 |
| `RGBA_ASTC_8x6_Format` | `37814` | ThreeTextureFormat::RgbaAstc8x6 (typed ID) | 部分 |
| `RGBA_ASTC_8x8_Format` | `37815` | ThreeTextureFormat::RgbaAstc8x8 (typed ID) | 部分 |
| `RGBA_ASTC_10x5_Format` | `37816` | ThreeTextureFormat::RgbaAstc10x5 (typed ID) | 部分 |
| `RGBA_ASTC_10x6_Format` | `37817` | ThreeTextureFormat::RgbaAstc10x6 (typed ID) | 部分 |
| `RGBA_ASTC_10x8_Format` | `37818` | ThreeTextureFormat::RgbaAstc10x8 (typed ID) | 部分 |
| `RGBA_ASTC_10x10_Format` | `37819` | ThreeTextureFormat::RgbaAstc10x10 (typed ID) | 部分 |
| `RGBA_ASTC_12x10_Format` | `37820` | ThreeTextureFormat::RgbaAstc12x10 (typed ID) | 部分 |
| `RGBA_ASTC_12x12_Format` | `37821` | ThreeTextureFormat::RgbaAstc12x12 (typed ID) | 部分 |
| `RGBA_BPTC_Format` | `36492` | ThreeTextureFormat::RgbaBptc (typed ID) | 部分 |
| `RGB_BPTC_SIGNED_Format` | `36494` | ThreeTextureFormat::RgbBptcSigned (typed ID) | 部分 |
| `RGB_BPTC_UNSIGNED_Format` | `36495` | ThreeTextureFormat::RgbBptcUnsigned (typed ID) | 部分 |
| `RED_RGTC1_Format` | `36283` | ThreeTextureFormat::RedRgtc1 (typed ID) | 部分 |
| `SIGNED_RED_RGTC1_Format` | `36284` | ThreeTextureFormat::SignedRedRgtc1 (typed ID) | 部分 |
| `RED_GREEN_RGTC2_Format` | `36285` | ThreeTextureFormat::RedGreenRgtc2 (typed ID) | 部分 |
| `SIGNED_RED_GREEN_RGTC2_Format` | `36286` | ThreeTextureFormat::SignedRedGreenRgtc2 (typed ID) | 部分 |
| `LoopOnce` | `2200` | animation / skin stage #184 | 后续门控 |
| `LoopRepeat` | `2201` | animation / skin stage #184 | 后续门控 |
| `LoopPingPong` | `2202` | animation / skin stage #184 | 后续门控 |
| `InterpolateDiscrete` | `2300` | animation / skin stage #184 | 后续门控 |
| `InterpolateLinear` | `2301` | animation / skin stage #184 | 后续门控 |
| `InterpolateSmooth` | `2302` | animation / skin stage #184 | 后续门控 |
| `InterpolateBezier` | `2303` | animation / skin stage #184 | 后续门控 |
| `ZeroCurvatureEnding` | `2400` | animation / skin stage #184 | 后续门控 |
| `ZeroSlopeEnding` | `2401` | animation / skin stage #184 | 后续门控 |
| `WrapAroundEnding` | `2402` | animation / skin stage #184 | 后续门控 |
| `NormalAnimationBlendMode` | `2500` | animation / skin stage #184 | 后续门控 |
| `AdditiveAnimationBlendMode` | `2501` | animation / skin stage #184 | 后续门控 |
| `TrianglesDrawMode` | `0` | TriangleDrawMode::Triangles (typed ID) | 部分 |
| `TriangleStripDrawMode` | `1` | TriangleDrawMode::Strip (typed ID) | 部分 |
| `TriangleFanDrawMode` | `2` | TriangleDrawMode::Fan (typed ID) | 部分 |
| `BasicDepthPacking` | `3200` | DepthPacking::Basic (typed ID) | 部分 |
| `RGBADepthPacking` | `3201` | DepthPacking::Rgba (typed ID) | 部分 |
| `RGBDepthPacking` | `3202` | DepthPacking::Rgb (typed ID) | 部分 |
| `RGDepthPacking` | `3203` | DepthPacking::Rg (typed ID) | 部分 |
| `TangentSpaceNormalMap` | `0` | NormalMapType::TangentSpace (typed ID) | 部分 |
| `ObjectSpaceNormalMap` | `1` | NormalMapType::ObjectSpace (typed ID) | 部分 |
| `NoColorSpace` | `''` | ColorSpace::NoColorSpace (typed string) | 部分 |
| `SRGBColorSpace` | `'srgb'` | ColorSpace::Srgb (typed string) | 部分 |
| `LinearSRGBColorSpace` | `'srgb-linear'` | ColorSpace::LinearSrgb (typed string) | 部分 |
| `LinearTransfer` | `'linear'` | ColorTransfer::Linear (typed string) | 部分 |
| `SRGBTransfer` | `'srgb'` | ColorTransfer::Srgb (typed string) | 部分 |
| `NoNormalPacking` | `''` | shader normal texture packing policy, no statically claimed equivalent | 后续门控 |
| `NormalRGPacking` | `'rg'` | shader normal texture packing policy, no statically claimed equivalent | 后续门控 |
| `NormalGAPacking` | `'ga'` | shader normal texture packing policy, no statically claimed equivalent | 后续门控 |
| `ZeroStencilOp` | `0` | StencilOperation::Zero (typed ID) | 部分 |
| `KeepStencilOp` | `7680` | StencilOperation::Keep (typed ID) | 部分 |
| `ReplaceStencilOp` | `7681` | StencilOperation::Replace (typed ID) | 部分 |
| `IncrementStencilOp` | `7682` | StencilOperation::Increment (typed ID) | 部分 |
| `DecrementStencilOp` | `7683` | StencilOperation::Decrement (typed ID) | 部分 |
| `IncrementWrapStencilOp` | `34055` | StencilOperation::IncrementWrap (typed ID) | 部分 |
| `DecrementWrapStencilOp` | `34056` | StencilOperation::DecrementWrap (typed ID) | 部分 |
| `InvertStencilOp` | `5386` | StencilOperation::Invert (typed ID) | 部分 |
| `NeverStencilFunc` | `512` | DepthFunction::Never via stencil-only ID methods | 部分 |
| `LessStencilFunc` | `513` | DepthFunction::Less via stencil-only ID methods | 部分 |
| `EqualStencilFunc` | `514` | DepthFunction::Equal via stencil-only ID methods | 部分 |
| `LessEqualStencilFunc` | `515` | DepthFunction::LessEqual via stencil-only ID methods | 部分 |
| `GreaterStencilFunc` | `516` | DepthFunction::Greater via stencil-only ID methods | 部分 |
| `NotEqualStencilFunc` | `517` | DepthFunction::NotEqual via stencil-only ID methods | 部分 |
| `GreaterEqualStencilFunc` | `518` | DepthFunction::GreaterEqual via stencil-only ID methods | 部分 |
| `AlwaysStencilFunc` | `519` | DepthFunction::Always via stencil-only ID methods | 部分 |
| `NeverCompare` | `512` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `LessCompare` | `513` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `EqualCompare` | `514` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `LessEqualCompare` | `515` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `GreaterCompare` | `516` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `NotEqualCompare` | `517` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `GreaterEqualCompare` | `518` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `AlwaysCompare` | `519` | sampler compare domain; not stencil compare or material depth enum despite same numbers | 后续门控 |
| `StaticDrawUsage` | `35044` | BufferUsage::Static (typed ID), UniformUsage::Static | 部分 |
| `DynamicDrawUsage` | `35048` | BufferUsage::Dynamic (typed ID), UniformUsage::Dynamic | 部分 |
| `StreamDrawUsage` | `35040` | BufferUsage::Stream (typed ID), UniformUsage::Stream | 部分 |
| `StaticReadUsage` | `35045` | no native BufferUsage / UniformUsage variant, backend read/copy ownership deferred | 后续门控 |
| `DynamicReadUsage` | `35049` | no native BufferUsage / UniformUsage variant, backend read/copy ownership deferred | 后续门控 |
| `StreamReadUsage` | `35041` | no native BufferUsage / UniformUsage variant, backend read/copy ownership deferred | 后续门控 |
| `StaticCopyUsage` | `35046` | no native BufferUsage / UniformUsage variant, backend read/copy ownership deferred | 后续门控 |
| `DynamicCopyUsage` | `35050` | no native BufferUsage / UniformUsage variant, backend read/copy ownership deferred | 后续门控 |
| `StreamCopyUsage` | `35042` | no native BufferUsage / UniformUsage variant, backend read/copy ownership deferred | 后续门控 |
| `GLSL1` | `'100'` | ShaderParameters.glsl_version string record; no shader execution | 部分 |
| `GLSL3` | `'300 es'` | ShaderParameters.glsl_version string record; no shader execution | 部分 |
| `WebGLCoordinateSystem` | `2000` | ClipSpace::OpenGl projection depth range only; no full renderer coordinate convention/id | 部分 |
| `WebGPUCoordinateSystem` | `2001` | ClipSpace::ZeroToOne projection depth range only; no full renderer coordinate convention/id | 部分 |
| `TimestampQuery` | `{ COMPUTE: 'compute', RENDER: 'render' }` | renderer/shader resource or scheduling; no equivalent claimed | 后续门控 |
| `InterpolationSamplingType` | `{ PERSPECTIVE: 'perspective', LINEAR: 'linear', FLAT: 'flat' }` | renderer/shader resource or scheduling; no equivalent claimed | 后续门控 |
| `InterpolationSamplingMode` | `{ NORMAL: 'normal', CENTROID: 'centroid', SAMPLE: 'sample', FIRST: 'first', EITHER: 'either' }` | renderer/shader resource or scheduling; no equivalent claimed | 后续门控 |
| `Compatibility` | `{ TEXTURE_COMPARE: 'depthTextureCompare' }` | renderer/shader resource or scheduling; no equivalent claimed | 后续门控 |
| `RenderObjectRefreshType` | `{ NONE: 0, SHARED: 1, FULL: 2 }` | renderer/shader resource or scheduling; no equivalent claimed | 后续门控 |

## 本轮剩余 src/extras 收口

固定 Git tree 的 `src/extras/` 有 27 个 JS 文件，原 [source-tree](source-tree.md) 均已分类（非 Claude addons 四目录）：3 后续门控（BackgroundBlurGenerator、Controls、CubeMapGenerator），4 本地专项（Earcut、PMREMGenerator、Curve、lib/earcut），20 部分（DataUtils、ImageUtils、ShapeUtils、TextureUtils，5 个其他 extras/core 文件，11 个 curves 文件含 barrel）。详见 [curves](curves.md) / [color management](color-management.md) / 资产工作线。[Interpolations.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/extras/core/Interpolations.js) 实际导出 CatmullRom、QuadraticBezier、CubicBezier 三个标量 helper；既有 native 具体曲线 evaluator 覆盖用途，但并无这三个独立标量导出、不能宣称逐值兼容；数值/几何精度按既有本地分工，不在收口时另行重复实现。Curves.js 实际 10 个曲线导出，全部已在 curves 表映射。无新增未分类文件。

普通 core 与 extras 静态范围首轮到此收口；余下真实缺失和行为差异继续由本地或既定门控阶段处理，不以补同名常量、空 flag 或重新列已有 API 代替工作。无主动云端编译或测试。
