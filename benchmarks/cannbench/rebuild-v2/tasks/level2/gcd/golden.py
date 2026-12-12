#!/usr/bin/python3
# coding=utf-8

# ----------------------------------------------------------------------------------------------------------
# Copyright (c) 2026 Huawei Technologies Co., Ltd.
# This program is free software, you can redistribute it and/or modify it under the terms and conditions of
# CANN Open Software License Agreement Version 2.0 (the "License").
# Please refer to the License for details. You may not use this file except in compliance with the License.
# THIS SOFTWARE IS PROVIDED ON AN "AS IS" BASIS, WITHOUT WARRANTIES OF ANY KIND, EITHER EXPRESS OR IMPLIED,
# INCLUDING BUT NOT LIMITED TO NON-INFRINGEMENT, MERCHANTABILITY, OR FITNESS FOR A PARTICULAR PURPOSE.
# See LICENSE in the root of the software repository for the full text of the License.
# ----------------------------------------------------------------------------------------------------------

import torch

"""
Gcd算子Torch Golden参考实现

计算两个整数的最大公约数
公式: y = gcd(x1, x2)
"""


def gcd(x1: torch.Tensor, x2: torch.Tensor) -> torch.Tensor:
    """
    计算两个整数的最大公约数

    公式: y = gcd(x1, x2)

    Args:
        x1: 第1个输入张量
        x2: 第2个输入张量

    Returns:
        输出张量，最大公约数（dtype 与输入一致）
    """
    x1_bc, x2_bc = torch.broadcast_tensors(x1, x2)
    dtype = x1_bc.dtype
    if dtype in (torch.int16, torch.int32):
        compute_dtype = torch.int32 if dtype == torch.int16 else torch.int64
        return torch.gcd(x1_bc.to(compute_dtype), x2_bc.to(compute_dtype)).to(dtype)

    minimum = torch.iinfo(dtype).min
    minimum_mask = (x1_bc == minimum) | (x2_bc == minimum)
    if not torch.any(minimum_mask):
        return torch.gcd(x1_bc, x2_bc)

    # Keep INT64_MIN out of torch.gcd: its positive absolute value is not representable.
    safe_x1 = torch.where(minimum_mask, 0, x1_bc)
    safe_x2 = torch.where(minimum_mask, 0, x2_bc)
    ordinary = torch.gcd(safe_x1, safe_x2)

    # gcd(2**63, b) is b's lowest set bit. Zero and INT64_MIN both require
    # 2**63, whose same-dtype two's-complement representation is INT64_MIN.
    other = torch.where(x1_bc == minimum, x2_bc, x1_bc)
    safe_other = torch.where(other == minimum, 0, other)
    lowest_bit = torch.bitwise_and(safe_other, -safe_other)
    boundary = torch.where(lowest_bit == 0, minimum, lowest_bit)
    return torch.where(minimum_mask, boundary, ordinary)
