export const formatToken = (value?: number | null): string => {
  if (value == null || !Number.isFinite(value)) return '-';
  if (value >= 1e9) return `${(value / 1e9).toFixed(2)}B`;
  if (value >= 1e6) return `${(value / 1e6).toFixed(2)}M`;
  if (value >= 1e3) return `${(value / 1e3).toFixed(2)}K`;
  return String(value);
};

export interface ThroughputSource {
  throughput?: number | null;
}

export const formatThroughput = (record?: ThroughputSource | null): string => {
  return formatThroughputValue(record?.throughput);
};

export const formatThroughputValue = (tps?: number | null): string => {
  if (tps == null || !Number.isFinite(tps)) return '-';
  return `${tps.toFixed(1)} token/s`;
};
