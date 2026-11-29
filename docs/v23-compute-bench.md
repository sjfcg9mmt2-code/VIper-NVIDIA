# V23.4 GPU-resident compute probe

Run scripts/v23-compute-bench.cmd from the x64 VS developer prompt. Uses public Windows SDK D3D12 and D3DCompiler; no external dependencies, title assets or SDK extensions. Verify adapter vendor 0x10de for NVIDIA.

Both paths execute eight identical standard compute dispatches on 1 MiB and 16 MiB buffers. Roundtrip explicitly copies the result to readback and reuploads it after each intermediate pass, with a fence per pass. Resident retains data in the UAV buffer, uses UAV barriers between passes and reads back once. Both include initial upload and final readback in measured wall time, exclude compilation, allocation and final validation. Compare every output byte against an unsigned CPU reference. Two warmups and five measured repetitions per path and size, alternating order. Report logical copied bytes (not measured physical PCIe traffic), submission count, median/min/max and validity.

This intentionally isolates redundant roundtrips; it does not show that real CPU consumers can be skipped or estimate renderer FPS. Buffer COMMON decay after each completed submission is relied upon; validation with the D3D12 debug layer and Windows runtime is pending. GPU timestamps are not added to this compute probe yet. No renderer modifications.
