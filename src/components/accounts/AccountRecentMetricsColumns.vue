<template>
  <el-table-column
    column-key="recentMetrics"
    label="近200次请求质量"
    :width="columnWidth('recentMetrics', 250)"
  >
    <template #header>
      <el-tooltip
        content="统计最近最多200条已结束的真实网关请求，悬浮各项指标可查看统计口径及样本数。"
      >
        <span>近200次请求质量</span>
      </el-tooltip>
    </template>
    <template #default="{ row }: { row: AccountRecentMetrics }">
      <div class="recent-metrics-cell">
        <el-tooltip
          v-for="metric in metrics"
          :key="metric.key"
          :content="`${metric.description} ${recentMetricsDescription(row.recent_200_request_count)}`"
        >
          <div>
            <span class="recent-metric-label">{{ metric.label }}: </span>
            <span
              class="recent-metric-value"
              :class="metricValueClass(metric.key, row[metric.key])"
              >{{ metric.format(row[metric.key]) }}</span
            >
          </div>
        </el-tooltip>
      </div>
    </template>
  </el-table-column>
</template>

<script setup lang="ts">
import type { AccountRecentMetrics } from '../../api/accountMetrics';
import { formatThroughputValue } from '../../utils/token';
import {
  formatMetricDuration,
  formatMetricRate,
  recentMetricsDescription,
} from '../../utils/accountMetrics';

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
  description: string;
  format: (value?: number | null) => string;
}> = [
  {
    key: 'recent_200_avg_cache_rate',
    label: '近200次平均缓存率',
    description: '同一200条窗口内成功请求已保存缓存率的算术平均，不按输入Token加权，0%计入。',
    format: formatMetricRate,
  },
  {
    key: 'recent_200_avg_throughput',
    label: '近200次平均吞吐量',
    description: '同一200条窗口内成功请求已保存有效吞吐量的算术平均，单位token/s。',
    format: formatThroughputValue,
  },
  {
    key: 'recent_200_success_rate',
    label: '近200次成功率',
    description: '最近最多200条已结束真实请求的成功条数 / 实际条数，包含失败和重试。',
    format: formatMetricRate,
  },
  {
    key: 'recent_200_avg_first_token_ms',
    label: '近200次平均首字耗时',
    description: '同一200条窗口内成功流式请求的有效首字耗时算术平均；非流式不使用总耗时代替。',
    format: formatMetricDuration,
  },
  {
    key: 'recent_200_avg_duration_ms',
    label: '近200次平均总耗时',
    description: '同一200条窗口内成功请求的有效总耗时算术平均。',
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
