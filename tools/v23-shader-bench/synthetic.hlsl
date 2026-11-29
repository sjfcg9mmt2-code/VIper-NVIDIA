// Standard HLSL, generated test workload only.
RWStructuredBuffer<uint> output : register(u0);
[numthreads(64,1,1)]
void main(uint3 id : SV_DispatchThreadID) {
    output[id.x] = (id.x * 1664525u + 1013904223u) ^ 0xa5a5a5a5u;
}
