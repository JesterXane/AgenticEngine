"""The style critic's measure: CSD style similarity between pictures and the bible's exemplars.

Track G, M15. Decided in DECISIONS.md: 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q23 B
(a GPU style critic, CSD against the exemplars, report-only); 2026-11-12, "Track G, M15 and
harvest-1621, the owner's open questions answered" (CSD approved under its licence as read); and
2026-11-12, "Track G, M15 how the style critic runs" (this script, run with the Python inside
ComfyUI's portable folder, which carries PyTorch and CUDA).

CSD is "Measuring Style Similarity in Diffusion Models" (Somepalli et al., 2024, arXiv 2404.01292),
code at github.com/learn2phoenix/CSD (MIT) and weights at huggingface.co/tomg-group-umd/CSD-ViT-L
(tagged CC BY 4.0). Its network is OpenAI CLIP's ViT-L/14 image tower with CSD's own style
projection. This file writes that tower out itself rather than importing OpenAI's `clip` package,
which ComfyUI's Python doesn't have; its layer names follow the checkpoint's, so the weights load
with every key matched. That this copy gives the same numbers as CSD's own code is not confirmed:
CSD's code could not be run here without installing `clip`.

Two commands, both run in the foreground:

  python csd_style.py convert <pytorch_model.bin> <out.safetensors>
      Reads CSD's published checkpoint (a Python pickle) with PyTorch's weights-only loader,
      allowing only the plain types it holds besides tensors (numpy numbers and the training
      run's saved settings), and writes the network's tensors alone as safetensors, which cannot
      run code. Done once.

  python csd_style.py score <weights.safetensors> <list.json>
      The list names exemplars and pictures: {"exemplars": [paths], "images": [paths]}. Prints one
      JSON object: for each picture, its cosine similarity of CSD style embeddings to each
      exemplar, the highest, and which exemplar that was.

Pictures are read with PIL; one with an alpha channel is laid over white first, since the model
saw opaque pictures and the exemplars' plain grounds are white (the builder's choice).
"""

import json
import sys

import numpy
import torch
import torch.nn as nn
import torch.nn.functional as F
from PIL import Image

SIZE = 224
MEAN = (0.48145466, 0.4578275, 0.40821073)
STD = (0.26862954, 0.26130258, 0.27577711)


class Block(nn.Module):
    def __init__(self, width, heads):
        super().__init__()
        self.attn = nn.MultiheadAttention(width, heads)
        self.ln_1 = nn.LayerNorm(width)
        self.mlp = nn.Sequential()
        self.mlp.add_module("c_fc", nn.Linear(width, width * 4))
        self.mlp.add_module("c_proj", nn.Linear(width * 4, width))
        self.ln_2 = nn.LayerNorm(width)

    def forward(self, x):
        y = self.ln_1(x)
        x = x + self.attn(y, y, y, need_weights=False)[0]
        y = self.ln_2(x)
        y = self.mlp.c_fc(y)
        y = y * torch.sigmoid(1.702 * y)  # CLIP's QuickGELU
        return x + self.mlp.c_proj(y)


class Transformer(nn.Module):
    def __init__(self, width, layers, heads):
        super().__init__()
        self.resblocks = nn.Sequential(*[Block(width, heads) for _ in range(layers)])

    def forward(self, x):
        return self.resblocks(x)


class Backbone(nn.Module):
    """CLIP ViT-L/14's image tower, without its projection (CSD sets it to None)."""

    def __init__(self, width=1024, layers=24, heads=16, patch=14):
        super().__init__()
        self.conv1 = nn.Conv2d(3, width, kernel_size=patch, stride=patch, bias=False)
        self.class_embedding = nn.Parameter(torch.zeros(width))
        self.positional_embedding = nn.Parameter(torch.zeros((SIZE // patch) ** 2 + 1, width))
        self.ln_pre = nn.LayerNorm(width)
        self.transformer = Transformer(width, layers, heads)
        self.ln_post = nn.LayerNorm(width)

    def forward(self, x):
        x = self.conv1(x)
        x = x.reshape(x.shape[0], x.shape[1], -1).permute(0, 2, 1)
        cls = self.class_embedding.to(x.dtype) + torch.zeros(x.shape[0], 1, x.shape[-1], dtype=x.dtype, device=x.device)
        x = torch.cat([cls, x], dim=1) + self.positional_embedding.to(x.dtype)
        x = self.ln_pre(x)
        x = self.transformer(x.permute(1, 0, 2)).permute(1, 0, 2)
        return self.ln_post(x[:, 0, :])


class Csd(nn.Module):
    def __init__(self):
        super().__init__()
        self.backbone = Backbone()
        self.last_layer_style = nn.Parameter(torch.zeros(1024, 768))
        self.last_layer_content = nn.Parameter(torch.zeros(1024, 768))

    def style(self, x):
        return F.normalize(self.backbone(x) @ self.last_layer_style, dim=1, p=2)


def convert(source, out):
    import argparse

    import numpy
    from numpy._core.multiarray import scalar
    from safetensors.torch import save_file

    allowed = [(scalar, "numpy.core.multiarray.scalar"), numpy.dtype, argparse.Namespace]
    allowed += [type(numpy.dtype(t)) for t in ("float64", "float32", "int64", "int32")]
    with torch.serialization.safe_globals(allowed):
        checkpoint = torch.load(source, map_location="cpu", weights_only=True)
    tensors = {}
    for key, value in checkpoint["model_state_dict"].items():
        tensors[key.removeprefix("module.")] = value.float().contiguous()
    save_file(tensors, out)
    print(json.dumps({"tensors": len(tensors), "out": out}))


def load(weights, device):
    from safetensors.torch import load_file

    model = Csd()
    missing, unexpected = model.load_state_dict(load_file(weights), strict=False)
    if missing or unexpected:
        raise SystemExit(f"the weights don't match the network: missing {missing}, unexpected {unexpected}")
    return model.to(device).eval()


def prepare(path):
    image = Image.open(path)
    if image.mode in ("RGBA", "LA", "P"):
        image = image.convert("RGBA")
        ground = Image.new("RGBA", image.size, (255, 255, 255, 255))
        image = Image.alpha_composite(ground, image)
    image = image.convert("RGB")
    w, h = image.size
    scale = SIZE / min(w, h)
    image = image.resize((max(SIZE, round(w * scale)), max(SIZE, round(h * scale))), Image.BICUBIC)
    w, h = image.size
    left, top = (w - SIZE) // 2, (h - SIZE) // 2
    image = image.crop((left, top, left + SIZE, top + SIZE))
    x = torch.from_numpy(numpy.asarray(image, dtype=numpy.float32).copy()) / 255.0
    x = (x - torch.tensor(MEAN)) / torch.tensor(STD)
    return x.permute(2, 0, 1)


def embed(model, paths, device):
    out = []
    with torch.no_grad():
        for start in range(0, len(paths), 8):
            batch = torch.stack([prepare(p) for p in paths[start : start + 8]]).to(device)
            out.append(model.style(batch).float().cpu())
    return torch.cat(out) if out else torch.zeros(0, 768)


def score(weights, listing):
    with open(listing, encoding="utf-8") as f:
        asked = json.load(f)
    device = "cuda" if torch.cuda.is_available() else "cpu"
    model = load(weights, device)
    exemplars, images = asked["exemplars"], asked["images"]
    ex = embed(model, exemplars, device)
    im = embed(model, images, device)
    sims = im @ ex.T if len(exemplars) and len(images) else torch.zeros(len(images), len(exemplars))
    results = []
    for i, path in enumerate(images):
        row = [round(float(s), 6) for s in sims[i]]
        best = max(range(len(row)), key=lambda j: row[j]) if row else None
        results.append({
            "image": path,
            "similarities": row,
            "best": row[best] if best is not None else None,
            "nearest": exemplars[best] if best is not None else None,
        })
    print(json.dumps({"device": device, "results": results}))


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "convert":
        convert(sys.argv[2], sys.argv[3])
    elif len(sys.argv) == 4 and sys.argv[1] == "score":
        score(sys.argv[2], sys.argv[3])
    else:
        raise SystemExit(__doc__)
