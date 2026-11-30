<template>
  <el-table-column
    v-for="metric in metrics"
    :key="metric.key"
    :column-key="metric.key"
    :label="metric.label"
    :width="columnWidth(metric.key, metric.width)"
  >
    <template #header>
      <el-tooltip :content="metric.description">
        <span>{{ metric.label }}</span>
      </el-tooltip>
    </template>
    <template #default="{ row }: { row: AccountRecentMetrics }">
      <el-tooltip :content="recentMetricsDescription(row.recent_200_request_count)">
        <span>{{ metric.format(row[metric.key]) }}</span>
      </el-tooltip>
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
const metrics: Array<{
  key: MetricKey;
  label: string;
  width: number;
  description: string;
  format: (value?: number | null) => string;
}> = [
  {
    key: 'recent_200_success_rate',
    label: '近200次成功率',
    width: 140,
    description: '最近最多200条已结束真实请求的成功条数 / 实际条数，包含失败和重试。',
    format: formatMetricRate,
  },
  {
    key: 'recent_200_avg_first_token_ms',
    label: '近200次平均首字耗时',
    width: 180,
    description: '同一200条窗口内成功流式请求的有效首字耗时算术平均；非流式不使用总耗时代替。',
    format: formatMetricDuration,
  },
  {
    key: 'recent_200_avg_duration_ms',
    label: '近200次平均总耗时',
    width: 170,
    description: '同一200条窗口内成功请求的有效总耗时算术平均。',
    format: formatMetricDuration,
  },
  {
    key: 'recent_200_avg_cache_rate',
    label: '近200次平均缓存率',
    width: 170,
    description: '同一200条窗口内成功请求已保存缓存率的算术平均，不按输入Token加权，0%计入。',
    format: formatMetricRate,
  },
  {
    key: 'recent_200_avg_throughput',
    label: '近200次平均吞吐量',
    width: 175,
    description: '同一200条窗口内成功请求已保存有效吞吐量的算术平均，单位token/s。',
    format: formatThroughputValue,
  },
];
</script>
