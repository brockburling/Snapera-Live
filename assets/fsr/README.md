# AMD FSR files

Snapera Live's "FSR 4 / 3.1" upscaler (Output → Performance → Upscaler) uses
AMD's own library. It needs these two files from AMD's FSR SDK in this
folder:

- `amd_fidelityfx_loader_vk.dll`
- `amd_fidelityfx_upscaler_vk.dll`

They're in the `Kits/FidelityFX/signedbin` folder of AMD's FidelityFX-SDK
(https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK), version 2.4.0.
Snapera Live was written against that version. They are AMD's signed files,
under AMD's license (binary redistribution, not MIT; see `packaging/notices/AMD FidelityFX SDK.txt`).

Without them Snapera Live uses FSR 1, which is built in.
