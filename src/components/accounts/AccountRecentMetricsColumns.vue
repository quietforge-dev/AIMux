<template>
  <el-table-column
    column-key="recentMetrics"
    label="近200次请求质量"
    :width="columnWidth('recentMetrics', 250)"
  >
    <template #default="{ row }: { row: AccountRecentMetrics }">
      <div class="recent-metrics-cell">
        <div v-for="metric in metrics" :key="metric.key">
          <span class="recent-metric-label">{{ metric.label }}: </span>
          <span
            class="recent-metric-value"
            :class="metricValueClass(metric.key, row[metric.key])"
            >{{ metric.format(row[metric.key]) }}</span
          >
        </div>
      </div>
    </template>
  </el-table-column>
</template>

<script setup lang="ts">
import type { AccountRecentMetrics } from '../../api/accountMetrics';
import { formatThroughputValue } from '../../utils/token';
import { formatMetricDuration, formatMetricRate } from '../../utils/accountMetrics';

defineProps<{ columnWidth: (key: string, defaultWidth?: number) => number | undefined }>();

type MetricKey = Exclude<keyof AccountRecentMetrics, 'recent_200_request_count'>;
const metricValueClass = (key: MetricKey, value?: number | null): string => {
  if (key !== 'recent_200_avg_cache_rate' || value == null || !Number.isFinite(value)) return '';
  if (value < 0.8) return 'is-danger';
  if (value <= 0.9) return 'is-warning';
  return '';
};

const metrics: Array<{
  key: MetricKey;
  label: string;
  format: (value?: number | null) => string;
}> = [
  {
    key: 'recent_200_avg_cache_rate',
    label: '近200次平均缓存率',
    format: formatMetricRate,
  },
  {
    key: 'recent_200_avg_throughput',
    label: '近200次平均吞吐量',
    format: formatThroughputValue,
  },
  {
    key: 'recent_200_success_rate',
    label: '近200次成功率',
    format: formatMetricRate,
  },
  {
    key: 'recent_200_avg_first_token_ms',
    label: '近200次平均首字耗时',
    format: formatMetricDuration,
  },
  {
    key: 'recent_200_avg_duration_ms',
    label: '近200次平均总耗时',
    format: formatMetricDuration,
  },
];
</script>

<style scoped>
.recent-metrics-cell {
  font-size: 12px;
  line-height: 1.45;
  white-space: nowrap;
}

.recent-metric-label {
  color: #667085;
}

.recent-metric-value {
  color: #1f2937;
}

.recent-metric-value.is-danger {
  color: #b42318;
}

.recent-metric-value.is-warning {
  color: #b54708;
}
</style>
