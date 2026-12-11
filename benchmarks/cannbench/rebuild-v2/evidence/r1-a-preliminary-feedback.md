# R1-A preliminary user-proxy feedback

Static review of the first written modules found two wrapper shortcuts that violate the agreed kernel-only computation rule:

- `arg_max.py`: rank-zero path returns `torch.zeros(...)` directly.
- `softmax.py`: rank-zero path returns `torch.ones_like(...)` directly; it also ignores scalar NaN/Inf behavior.

Please use allocation plus a real Triton computation/store (or route scalar input through the existing reduction kernel with one logical element). Preserve the Golden dimension validation and scalar behavior. Do not remove the branches or weaken the checker. No exhaustive matrix is required: one finite scalar and one NaN scalar smoke are sufficient for the changed path.

Before completing R1-A, run `python tools/audit_candidates.py`. Root exports still cover only Exp until integration, but the audit also scans all written candidate/helper modules for prohibited patterns. Shared audit findings in another owner's files should be reported, not edited.

This is a preliminary review, not batch acceptance. The original candidate sources and timeout failures remain unapproved.
