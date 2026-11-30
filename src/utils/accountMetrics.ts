export const formatMetricRate = (value?: number | null): string =>
  value == null || !Number.isFinite(value) ? '-' : `${(value * 100).toFixed(2)}%`;

export const formatMetricDuration = (value?: number | null): string =>
  value == null || !Number.isFinite(value) ? '-' : `${(value / 1000).toFixed(2)} 秒`;

export const recentMetricsDescription = (count?: number): string =>
  `跨天统计该账号最近最多200条已结束的真实网关请求，当前${count ?? 0}条（含重试）；成功率沿用使用记录状态，其余指标只平均成功且对应字段有效的样本，缺失值不计入，缓存率0%计入。不含监控和手动测试。`;
