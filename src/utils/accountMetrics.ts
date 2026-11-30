export const formatMetricRate = (value?: number | null): string =>
  value == null || !Number.isFinite(value) ? '-' : `${(value * 100).toFixed(2)}%`;

export const formatMetricDuration = (value?: number | null): string =>
  value == null || !Number.isFinite(value) ? '-' : `${(value / 1000).toFixed(2)} 秒`;
