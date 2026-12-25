<template>
  <div class="page">
    <div class="page-toolbar page-toolbar-end">
      <div>
        <el-button :loading="loading" @click="load">刷新</el-button>
        <el-button :disabled="!hasCustomWidths" @click="resetColumnWidths">恢复默认列宽</el-button>
      </div>
    </div>

    <div class="summary-cards">
      <section v-for="group in groups" :key="group.key" class="summary-line">
        <h3 class="summary-card-title">{{ group.label }}</h3>
        <div v-for="metric in metrics" :key="metric.key" class="summary-card">
          <span class="summary-label">{{ metric.label }}</span>
          <strong class="summary-value">
            {{
              metric.key === 'cache_rate'
                ? rate(summary(group.key).cache_rate)
                : formatToken(summary(group.key)[metric.key])
            }}
          </strong>
        </div>
      </section>
    </div>

    <el-divider />
    <h3>启用账号今日统计 / 近200次请求质量</h3>
    <el-table
      :key="tableKey"
      :data="accounts"
      border
      class="compact-table"
      scrollbar-always-on
      @header-dragend="handleColumnResize"
    >
      <el-table-column
        column-key="accountName"
        label="账号"
        :width="columnWidth('accountName')"
        min-width="110"
      >
        <template #default="{ row }">
          <span>{{ row.account_name }}</span>
          <CacheRateDistributionPopover :account-id="row.account_id" />
        </template>
      </el-table-column>
      <el-table-column
        column-key="accountType"
        prop="account_type"
        label="类型"
        :width="columnWidth('accountType', 84)"
      />
      <el-table-column
        column-key="multiplier"
        prop="multiplier"
        label="倍率"
        :width="columnWidth('multiplier', 56)"
      >
        <template #default="{ row }">{{ Number(row.multiplier).toFixed(2) }}</template>
      </el-table-column>
      <el-table-column
        column-key="priority"
        prop="priority"
        label="优先级"
        :width="columnWidth('priority', 64)"
      />
      <el-table-column
        column-key="totalTokens"
        label="总Token"
        :width="columnWidth('totalTokens')"
        min-width="88"
      >
        <template #default="{ row }">{{ formatToken(row.total_tokens) }}</template>
      </el-table-column>
      <el-table-column
        column-key="inputTokens"
        label="总输入"
        :width="columnWidth('inputTokens')"
        min-width="88"
      >
        <template #default="{ row }">{{ formatToken(row.input_tokens) }}</template>
      </el-table-column>
      <el-table-column
        column-key="outputTokens"
        label="总输出"
        :width="columnWidth('outputTokens')"
        min-width="88"
      >
        <template #default="{ row }">{{ formatToken(row.output_tokens) }}</template>
      </el-table-column>
      <el-table-column
        column-key="cachedTokens"
        label="总缓存"
        :width="columnWidth('cachedTokens')"
        min-width="88"
      >
        <template #default="{ row }">{{ formatToken(row.cached_tokens) }}</template>
      </el-table-column>
      <el-table-column
        column-key="cacheRate"
        label="缓存率"
        :width="columnWidth('cacheRate')"
        min-width="86"
      >
        <template #default="{ row }">
          <CacheRateEstimateCell :account="row" :prices="data?.cache_rate_reference_prices" />
        </template>
      </el-table-column>
      <AccountRecentMetricsColumns :column-width="columnWidth" />
    </el-table>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import AccountRecentMetricsColumns from '../../components/accounts/AccountRecentMetricsColumns.vue';
import CacheRateEstimateCell from '../../components/statistics/CacheRateEstimateCell.vue';
import CacheRateDistributionPopover from '../../components/usage/CacheRateDistributionPopover.vue';
import { usageApi, type Statistics, type TokenSummary } from '../../api/usage';
import { formatMetricRate } from '../../utils/accountMetrics';
import { formatToken } from '../../utils/token';
import { useTableColumnWidths } from '../../composables/useTableColumnWidths';

const { tableKey, hasCustomWidths, columnWidth, handleColumnResize, resetColumnWidths } =
  useTableColumnWidths('statistics');
type SummaryKey = 'total' | 'yesterday' | 'today';
type MetricKey = keyof TokenSummary;

const groups: Array<{ key: SummaryKey; label: string }> = [
  { key: 'total', label: '总计' },
  { key: 'yesterday', label: '昨日' },
  { key: 'today', label: '今日' },
];
const metrics: Array<{ key: MetricKey; label: string }> = [
  { key: 'total_tokens', label: '总Token' },
  { key: 'input_tokens', label: '总输入' },
  { key: 'output_tokens', label: '总输出' },
  { key: 'cached_tokens', label: '总缓存' },
  { key: 'cache_rate', label: '缓存率' },
];
const emptySummary: TokenSummary = {
  input_tokens: 0,
  output_tokens: 0,
  cached_tokens: 0,
  total_tokens: 0,
  cache_rate: null,
};
const data = ref<Statistics>();
const loading = ref(false);
const accounts = computed(() => data.value?.accounts_today ?? []);
const summary = (key: SummaryKey) => data.value?.[key] ?? emptySummary;

const load = async () => {
  loading.value = true;
  try {
    data.value = await usageApi.statistics();
  } finally {
    loading.value = false;
  }
};

const rate = formatMetricRate;

onMounted(load);
</script>

<style scoped>
.summary-cards {
  display: grid;
  gap: 10px;
  margin-bottom: 18px;
}

.summary-line {
  display: grid;
  grid-template-columns: 64px repeat(5, minmax(0, 1fr));
  gap: 10px;
  align-items: stretch;
}

.summary-card {
  background: #fff;
  border: 1px solid #e5e7eb;
  border-radius: 8px;
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 5px;
  min-width: 0;
}

.summary-card-title {
  margin: 0;
  display: flex;
  align-items: center;
  font-size: 16px;
}

.summary-label,
.summary-value {
  white-space: nowrap;
}

.summary-label {
  color: #667085;
}

.summary-value {
  color: #1f2937;
  font-size: 17px;
}

.page > h3 {
  margin: 0 0 10px;
  font-size: 16px;
}

@media (max-width: 1280px) {
  .summary-line {
    grid-template-columns: 56px repeat(5, minmax(130px, 1fr));
    overflow-x: auto;
  }
}
</style>
