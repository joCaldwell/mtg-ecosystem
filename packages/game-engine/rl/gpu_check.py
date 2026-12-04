# Preflight: masked entity-transformer forward/backward/optimizer step, GPU vs CPU.
import sys, time, torch, torch.nn as nn
def run(dev, B=256, E=256, C=128, d=128, layers=4, steps=20, amp=False):
    torch.manual_seed(0)
    enc = nn.TransformerEncoder(nn.TransformerEncoderLayer(d, 4, 4*d, batch_first=True, norm_first=True), layers).to(dev)
    inp, q, v = nn.Linear(34, d).to(dev), nn.Linear(d, d).to(dev), nn.Linear(d, 4).to(dev)
    params = [*enc.parameters(), *inp.parameters(), *q.parameters(), *v.parameters()]
    opt = torch.optim.AdamW(params, 3e-4)
    x = torch.randn(B, E, 34, device=dev); pad = torch.rand(B, E, device=dev) > 0.5
    pad[:, 0] = False
    cand = torch.randint(0, E, (B, C), device=dev); cmask = torch.rand(B, C, device=dev) > 0.7; cmask[:, 0] = True
    tgt = torch.randint(0, C, (B,), device=dev); win = torch.randint(0, 4, (B,), device=dev)
    def step(train):
        with torch.autocast(dev.type, dtype=torch.float16, enabled=amp):
            h = enc(inp(x), src_key_padding_mask=pad)
            g = h.masked_fill(pad[..., None], 0).sum(1) / (~pad).sum(1, keepdim=True)
            ch = torch.gather(h, 1, cand[..., None].expand(-1, -1, h.size(-1)))
            logits = (ch * q(g)[:, None]).sum(-1).float().masked_fill(~cmask, -1e9)
            loss = nn.functional.cross_entropy(logits, tgt) + nn.functional.cross_entropy(v(g).float(), win)
        if train:
            opt.zero_grad(); loss.backward(); opt.step()
        return loss
    def timed(train):
        for _ in range(3): step(train)
        if dev.type == "cuda": torch.cuda.synchronize(dev)
        t = time.perf_counter()
        for _ in range(steps): l = step(train)
        l.item()
        if dev.type == "cuda": torch.cuda.synchronize(dev)
        return B * steps / (time.perf_counter() - t), l.item()
    with torch.no_grad(): inf, _ = timed(False)
    tr, loss = timed(True)
    n = sum(p.numel() for p in params)
    print(f"{str(dev):7} amp={amp!s:5} params={n/1e6:.2f}M infer={inf:9.0f} obs/s train={tr:8.0f} obs/s loss={loss:.3f} finite={loss==loss}", flush=True)
for i in range(torch.cuda.device_count()):
    p = torch.cuda.get_device_properties(i); print(i, p.name, f"{p.total_memory/2**30:.1f} GiB")
which = sys.argv[1]
if which == "cpu": torch.set_num_threads(16); run(torch.device("cpu"), steps=5)
else:
    d = torch.device(which); run(d); run(d, amp=True); run(d, B=1024, amp=True)
    print("peak GiB", torch.cuda.max_memory_allocated(d)/2**30)
