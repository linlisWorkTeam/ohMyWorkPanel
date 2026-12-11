# Gcd 算子 API 描述

## 1. 算子简介

计算两个整数的最大公约数。

**主要应用场景**：
- 整数约分与最简分数计算
- 数组维度对齐与分块策略中的公因子计算
- 密码学中的模运算与欧几里得算法相关场景

**算子特征**：
- 难度等级：L2（Broadcast）
- 双输入单输出，逐元素运算，输入支持广播

## 2. 算子定义

### 数学公式

$$
y = \gcd(x_1, x_2)
$$

其中 $\gcd(a, b)$ 表示 $a$ 与 $b$ 的最大公约数，即同时整除 $a$ 和 $b$ 的最大正整数。当 $a = b = 0$ 时，$\gcd(0, 0) = 0$。

## 3. 接口规范

### 算子原型

```python
cann_bench.gcd(Tensor x1, Tensor x2) -> Tensor y
```

### 输入参数说明

| 参数 | 类型 | 默认值 | 描述 |
|------|------|--------|------|
| x1 | Tensor | 必选 | 第1个输入张量 |
| x2 | Tensor | 必选 | 第2个输入张量 |

### 输出

| 参数 | Shape | dtype | 描述 |
|------|-------|-------|------|
| y | 广播后的 shape | 与输入一致 | 输出张量，最大公约数 |

### 数据类型

| 输入 dtype | 输出 dtype |
|-----------|-----------|
| int16 | int16 |
| int32 | int32 |
| int64 | int64 |

### 规则与约束

- 两个输入张量的 shape 需满足广播规则，输出 shape 为广播后的 shape
- 两个输入张量的 dtype 必须一致
- 仅支持整数类型（int16、int32、int64）
- 数学结果可表示时返回非负最大公约数，`gcd(0, 0) = 0`。
- 当数学结果为 `2^(位宽-1)` 时，正值无法用输出的有符号 dtype 表示，约定返回该 dtype 的 `INT_MIN` 回绕位型。例如 `gcd(INT_MIN, 0)` 和 `gcd(INT_MIN, INT_MIN)` 返回 `INT_MIN`。此约定不适用于可表示结果：`gcd(INT_MIN, 5)` 必须返回 `1`，不能返回 `-1`。
- Golden 对 int16 / int32 升精计算；对 int64 的 `INT_MIN` 使用整数位运算处理，避免对其取绝对值溢出。输出 dtype 与输入保持一致。

### 支持范围

输入 tensor 各维度与参数的支持范围：

| 维度 / 参数 | 范围 | 备注 |
|---|---|---|
| `rank`（输入张量维度数） | 1 ~ 8 | cases.csv 实测 1D ~ 5D；x1 与 x2 rank 可不同，按广播规则对齐 |
| `shape[i]`（每一维大小） | 1 ~ 2097152 | cases.csv 实测 1 ~ 1048583；x1 与 x2 对应维度需满足广播（相等或一方为 1） |
| 广播后总元素数 | 1 ~ 2^27 | cases.csv 实测最大约 67M（8192×8192，case 4） |
| 输入 dtype | int16 / int32 / int64 | x1/x2/y 必须同 dtype；不支持浮点 |
| `x1`/`x2` 元素值（int16） | -32768 ~ 32767 | cases.csv 实测覆盖 int16 完整范围（case 4） |
| `x1`/`x2` 元素值（int32） | -2^31 ~ 2^31-1 | cases.csv 实测覆盖 int32 完整范围（case 5） |
| `x1`/`x2` 元素值（int64） | -2^63 ~ 2^63-1 | cases.csv 实测 ≤ ±100000（case 3/9/20） |

## 4. 精度要求

int16、int32、int64 输出均须与参考结果逐元素完全一致，不使用浮点 MERE / MARE 容差。无法表示的正结果按上述 `INT_MIN` 回绕约定比较，不能通过浮点转换进行近似判断。


## 5. 标准 Golden 代码

```python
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
```

## 6. 额外信息

### 算子调用示例

```python
import torch
import cann_bench

x1 = torch.randint(-1000, 1000, (1024, 1024), dtype=torch.int32, device="npu")
x2 = torch.randint(-1000, 1000, (1024, 1024), dtype=torch.int32, device="npu")
y = cann_bench.gcd(x1, x2)

# 广播场景
x1 = torch.randint(-100, 100, (2048, 512), dtype=torch.int16, device="npu")
x2 = torch.randint(-10, 10, (1, 512), dtype=torch.int16, device="npu")
y = cann_bench.gcd(x1, x2)
```
